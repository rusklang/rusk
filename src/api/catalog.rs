use crate::syntax::ast;
use crate::syntax::ast::{Expression, GenericParameter, Lexeme, TypeName, TypedBinding};
use serde_json::{Value, json};
use std::collections::BTreeMap;

mod comments;
mod contracts;
mod walk;

#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Span {
    pub file: String,
    pub line: u32,
    pub column: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Origin {
    Standard,
    User,
}
impl Origin {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Standard => "stdlib",
            Self::User => "user",
        }
    }
}

pub(super) struct File {
    pub origin: Origin,
    pub path: String,
    pub description: String,
}

pub(super) struct Entry {
    pub origin: Origin,
    pub name: String,
    pub kind: &'static str,
    pub signature: String,
    pub owner: Option<String>,
    pub implemented: Option<String>,
    pub scope: Vec<String>,
    pub description: Option<String>,
    pub position: Span,
    pub id: String,
    pub type_parameters: Vec<String>,
    pub parameters: Vec<Parameter>,
    pub return_type: Option<String>,
    pub internal: bool,
}
impl Entry {
    pub fn qualified_name(&self) -> String {
        let name = match &self.owner {
            Some(owner)
                if matches!(
                    self.kind,
                    "variant"
                        | "method"
                        | "associated type"
                        | "associated constant"
                        | "associated function"
                ) =>
            {
                format!("{owner}::{}", self.name)
            }
            Some(owner) => format!("{owner}.{}", self.name),
            None => self.name.clone(),
        };
        if self.scope.is_empty() {
            name
        } else {
            format!("{} / {name}", self.scope.join(" / "))
        }
    }
    pub fn json(&self) -> Value {
        json!({
            "id": self.id,
            "origin": self.origin.label(),
            "name": self.name,
            "kind": self.kind,
            "signature": self.signature,
            "owner": self.owner,
            "scope": self.scope,
            "qualified_name": self.qualified_name(),
            "description": self.description,
            "file": self.position.file,
            "line": self.position.line,
            "column": self.position.column,
            "type_parameters": self.type_parameters,
            "parameters": self.parameters.iter().map(Parameter::json).collect::<Vec<_>>(),
            "return_type": self.return_type,
            "internal": self.internal,
        })
    }
}

pub(super) struct Parameter {
    name: String,
    ty: String,
    by_ref: bool,
    named_only: bool,
    default: Option<String>,
}
impl Parameter {
    fn new(arg: &TypedBinding) -> Self {
        Self {
            name: arg.name.text.clone(),
            ty: type_text(&arg.ty),
            by_ref: arg.by_ref,
            named_only: arg.named,
            default: arg.default.as_ref().map(|expr| match expr {
                Expression::Number(t)
                | Expression::Char(t)
                | Expression::Str(t)
                | Expression::Name(t) => t.text.clone(),
                Expression::Negate { operand, .. } => match operand.as_ref() {
                    Expression::Number(t) => format!("-{}", t.text),
                    _ => "…".into(),
                },
                Expression::Bool { value, .. } => value.to_string(),
                Expression::Unit(_) => "()".into(),
                _ => "…".into(),
            }),
        }
    }
    fn signature(&self) -> String {
        let mut text = if self.by_ref {
            String::from("ref ")
        } else {
            String::new()
        };
        text.push_str(&self.name);
        if self.name == "self" && self.ty == "Self" {
            return text;
        }
        text.push_str(": ");
        text.push_str(&self.ty);
        if let Some(default) = &self.default {
            text.push_str(" = ");
            text.push_str(default);
        }
        text
    }
    fn json(&self) -> Value {
        json!({
            "name": self.name,
            "type": self.ty,
            "binding": null,
            "access": null,
            "escape": null,
            "by_ref": self.by_ref,
            "named_only": self.named_only,
            "default": self.default,
        })
    }
}

#[derive(Default)]
pub(super) struct Catalog {
    pub files: Vec<File>,
    pub entries: Vec<Entry>,
}
impl Catalog {
    pub fn add(
        &mut self,
        origin: Origin,
        path: &str,
        text: &str,
        unit: &ast::File,
        private: &[&str],
        opaque: &[&str],
    ) {
        let (description, mut notes) = comments::collect(text);
        self.files.push(File {
            origin,
            path: path.into(),
            description,
        });
        let mut add = |mut entry: Entry| {
            let pos = &entry.position;
            entry.description = notes.remove(&(pos.line, pos.column));
            entry.internal = origin == Origin::Standard
                && (!entry.scope.is_empty()
                    || entry.name.starts_with("__")
                    || private.contains(&entry.name.as_str())
                    || entry.owner.as_deref().is_some_and(|o| {
                        o.starts_with("__")
                            || (matches!(entry.kind, "field" | "variant") && opaque.contains(&o))
                    }));
            self.entries.push(entry);
        };
        walk::Declarations::new(origin, path, &mut add).items(&unit.items);
    }

    pub fn finish(&mut self) {
        self.files
            .sort_by(|a, b| (a.origin, &a.path).cmp(&(b.origin, &b.path)));
        self.entries
            .sort_by(|a, b| (a.origin, &a.position).cmp(&(b.origin, &b.position)));
        let mut identifiers = BTreeMap::<String, usize>::new();
        for entry in &mut self.entries {
            let id = identifier(entry);
            let count = identifiers.entry(id.clone()).or_default();
            *count += 1;
            entry.id = if *count == 1 {
                id
            } else {
                format!("{id}-{count}")
            };
        }
    }
}

fn entry(
    origin: Origin,
    file: &str,
    name: &Lexeme,
    kind: &'static str,
    signature: String,
    owner: Option<String>,
) -> Entry {
    Entry {
        origin,
        name: name.text.clone(),
        kind,
        signature,
        owner,
        implemented: None,
        scope: vec![],
        description: None,
        position: Span {
            file: file.into(),
            line: name.position.line,
            column: name.position.column,
        },
        id: String::new(),
        type_parameters: vec![],
        parameters: vec![],
        return_type: None,
        internal: false,
    }
}

fn generics(params: &[GenericParameter]) -> Vec<String> {
    params
        .iter()
        .map(|p| match &p.kind {
            Some(kind) => format!("{}: {}", p.name.text, kind.text),
            None => format!("{}{}", p.name.text, contracts::bounds(&p.bounds)),
        })
        .collect()
}

fn type_text(ty: &TypeName) -> String {
    let arguments = ty.arguments.iter().map(type_text).collect::<Vec<_>>();
    if ty.name.text == "Tuple" && arguments.len() >= 2 {
        format!("({})", arguments.join(", "))
    } else {
        format!("{}{}", ty.name.text, generic_suffix(&arguments))
    }
}

fn function(origin: Origin, file: &str, f: &ast::Function) -> Entry {
    let type_parameters = generics(&f.type_parameters);
    let parameters = f.parameters.iter().map(Parameter::new).collect::<Vec<_>>();
    let result = f
        .result
        .as_ref()
        .map_or_else(|| "Unit".to_owned(), type_text);
    let mut args = parameters
        .iter()
        .map(Parameter::signature)
        .collect::<Vec<_>>();
    if let Some(index) = parameters.iter().position(|p| p.named_only) {
        args.insert(index, "*".into());
    }
    let signature = format!(
        "fn {}{}({}) -> {result}{}",
        f.name.text,
        generic_suffix(&type_parameters),
        args.join(", "),
        contracts::predicates(&f.predicates)
    );
    let mut e = entry(origin, file, &f.name, "function", signature, None);
    e.type_parameters = type_parameters;
    e.parameters = parameters;
    e.return_type = Some(result);
    e
}

fn generic_suffix(parameters: &[String]) -> String {
    if parameters.is_empty() {
        String::new()
    } else {
        format!("<{}>", parameters.join(", "))
    }
}

fn identifier(entry: &Entry) -> String {
    // FNV-1a over source identity and the declaration, independent of spans.
    let mut hash = 0xcbf29ce484222325u64;
    for part in [
        entry.origin.label(),
        entry.position.file.as_str(),
        entry.kind,
        entry.owner.as_deref().unwrap_or_default(),
        entry.signature.as_str(),
    ]
    .into_iter()
    .chain(entry.scope.iter().map(String::as_str))
    {
        for byte in part.bytes().chain([0]) {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
        }
    }
    format!("api-{}-{hash:016x}", entry.origin.label())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{source::SourceFiles, syntax};

    fn inspect(origin: Origin, text: &str) -> Catalog {
        let path = "api.rusk";
        let mut sources = SourceFiles::default();
        let file = sources.add(path.into(), None);
        let unit = syntax::parse_file(text, file, &sources).unwrap();
        let mut catalog = Catalog::default();
        catalog.add(origin, path, text, &unit, &[], &[]);
        catalog.finish();
        catalog
    }

    #[test]
    fn trait_entries_preserve_owners_docs_and_constraints() {
        let text = "/// A sequence
trait Seq<T>: Base + Sized where T: Ord {
    /// Item type
    type Item: Eq;
    /// Count
    const N: Int;
    fn get(ref self, k:Int)->Self::Item;
}
/// Vector implementation
impl<T:Ord> Seq<T> for Vec<T> {type Item=T;const N:Int=1;fn get(ref self,k:Int)->T{return self[k];}}
fn choose<I:Seq<Int,Item=Int>>(v:I)->I::Item where I::Item:Eq {return v.get(0);}
/// A key
#[derive(Eq)] struct Key{}
";
        let c = inspect(Origin::User, text);
        let find = |q: &str| c.entries.iter().find(|e| e.qualified_name() == q).unwrap();
        assert_eq!(
            find("Seq").signature,
            "trait Seq<T>: Base + Sized where T: Ord"
        );
        assert_eq!(find("Seq").description.as_deref(), Some("A sequence"));
        assert_eq!(find("Seq::Item").description.as_deref(), Some("Item type"));
        assert_eq!(find("Seq::N").description.as_deref(), Some("Count"));
        assert_eq!(
            find("Seq::get").signature,
            "fn get(ref self, k: Int) -> Self::Item"
        );
        assert_eq!(find("Vec<T>::get").kind, "method");
        assert_eq!(
            find("Vec").description.as_deref(),
            Some("Vector implementation")
        );
        assert!(
            find("Vec<T>::get")
                .signature
                .starts_with("impl<T: Ord> Seq<T> for Vec<T>")
        );
        assert_eq!(find("Key").signature, "#[derive(Eq)] struct Key");
        assert_eq!(
            find("choose").signature,
            "fn choose<I: Seq<Int, Item = Int>>(v: I) -> I::Item where I::Item: Eq"
        );
        assert_eq!(find("Key").description.as_deref(), Some("A key"));
    }

    #[test]
    fn standard_local_declarations_are_internal_but_user_locals_remain_visible() {
        for origin in [Origin::Standard, Origin::User] {
            let catalog = inspect(origin, "fn public(){fn helper(){}struct Local{value:Int;}}");
            assert_eq!(catalog.entries.len(), 4);
            for entry in catalog.entries {
                assert_eq!(entry.scope.is_empty(), entry.name == "public");
                assert_eq!(
                    entry.internal,
                    origin == Origin::Standard && entry.name != "public"
                );
            }
        }
    }

    #[test]
    fn attaches_markdown_to_declarations_fields_and_variants() {
        let text = "// license\n//! 概要\n\n//! # Examples\n/// a type\nstruct S{\n/// field\nx:Int;}\n/// choice\nenum E{\n/// variant\nA(Int)}\n/// function\n///\n///     wt f(1);\nfn f(x:Int)->Int{return x;}";
        for source in [text.to_string(), text.replace('\n', "\r\n")] {
            let catalog = inspect(Origin::User, &source);
            assert_eq!(catalog.files[0].description, "概要\n\n# Examples");
            let notes: Vec<_> = catalog
                .entries
                .iter()
                .map(|e| (e.name.as_str(), e.description.as_deref()))
                .collect();
            assert_eq!(
                notes,
                [
                    ("S", Some("a type")),
                    ("x", Some("field")),
                    ("E", Some("choice")),
                    ("A", Some("variant")),
                    ("f", Some("function\n\n    wt f(1);"))
                ]
            );
        }
    }

    #[test]
    fn blank_lines_ordinary_comments_and_inline_comments_do_not_attach() {
        let text = "/// separated\n\nfn a(){}\n/// interrupted\n// ordinary\nfn b(){}\nfn c(){} /// inline\nfn d(){}\n//! late file comment\nfn e(){}\n/// before include\ninclude \"missing.rusk\";fn f(){}\n//// ignored\nfn g(){}";
        let catalog = inspect(Origin::User, text);
        assert!(catalog.files[0].description.is_empty());
        assert_eq!(catalog.entries.len(), 7);
        assert!(catalog.entries.iter().all(|e| e.description.is_none()));
    }
}

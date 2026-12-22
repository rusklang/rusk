//! Resolve calls on abstract receivers before specialization. A concrete
//! type's additional methods must not change the meaning of a generic body.
mod walk;
use super::super::Signatures;
use super::*;

// A recorded None selects free-function dot syntax. Unrecorded sites
// have concrete receivers and use ordinary overload priority.
pub(in crate::hir::lower) type Dispatch = HashMap<Position, Option<Position>>;

struct Body<'a> {
    signatures: &'a Signatures<'a>,
    sources: &'a SourceFiles,
    bounds: HashMap<String, Vec<&'a Contract>>,
    dispatch: Dispatch,
}

impl Contracts<'_> {
    pub(in crate::hir::lower) fn check_body(
        &self,
        function: &ast::Function,
        method: Option<&Method>,
        signatures: &Signatures<'_>,
        sources: &SourceFiles,
    ) -> Result<Dispatch, String> {
        let mut body = Body {
            signatures,
            sources,
            bounds: HashMap::new(),
            dispatch: Dispatch::new(),
        };
        if let Some(m) = method.filter(|m| m.default_body)
            && let Some(def) = self
                .traits
                .values()
                .find(|d| Some(trait_name(d).position) == m.trait_id)
        {
            body.include("Self", def);
        }
        for p in &function.type_parameters {
            if p.kind.is_none() {
                body.bounds.entry(p.name.text.clone()).or_default();
                for bound in &p.bounds {
                    body.include(&p.name.text, self.traits[bound.name.text.as_str()]);
                }
            }
        }
        for pred in &function.predicates {
            if pred.subject.arguments.is_empty() {
                for bound in &pred.bounds {
                    body.include(
                        &pred.subject.name.text,
                        self.traits[bound.name.text.as_str()],
                    );
                }
            }
        }
        if !body.bounds.is_empty() {
            body.function(function, HashMap::new())?;
        }
        Ok(body.dispatch)
    }
}

impl<'a> Body<'a> {
    fn include(&mut self, owner: &str, def: &'a Contract) {
        let available = self.bounds.entry(owner.to_owned()).or_default();
        if available
            .iter()
            .any(|d| trait_name(d).position == trait_name(def).position)
        {
            return;
        }
        available.push(def);
        if let ContractHead::Trait { parents, .. } = &def.head {
            for parent in parents {
                self.include(
                    owner,
                    self.signatures.contracts.traits[parent.name.text.as_str()],
                );
            }
        }
    }

    fn resolve(&mut self, owner: &str, name: &Lexeme, dot: bool) -> Result<Option<String>, String> {
        let Some(bounds) = self.bounds.get(owner) else {
            return Ok(None);
        };
        let member = |def: &'a Contract| {
            def.items.iter().find_map(|item| {
                if let ast::AssociatedItem::Function { declaration: f, .. } = item
                    && f.name.text == name.text
                    && (!dot || f.parameters.first().is_some_and(|p| p.name.text == "self"))
                {
                    Some(f.as_ref())
                } else {
                    None
                }
            })
        };
        let mut choices = bounds
            .iter()
            .filter_map(|d| member(d).map(|f| (trait_name(d), f)));
        if let Some((provider, f)) = choices.next() {
            if let Some((other, _)) = choices.next() {
                return Err(error(
                    self.sources,
                    name,
                    format!(
                        "ambiguous method '{}' on '{owner}': '{}' and '{}'",
                        name.text, provider.text, other.text
                    ),
                ));
            }
            self.dispatch.insert(name.position, Some(provider.position));
            return Ok(f.result.as_ref().and_then(|t| {
                if t.arguments.is_empty() && t.name.text == "Self" {
                    Some(owner.to_owned())
                } else {
                    t.name
                        .text
                        .strip_prefix("Self::")
                        .map(|item| format!("{owner}::{item}"))
                }
            }));
        }
        if dot && self.signatures.named(name).next().is_some() {
            self.dispatch.insert(name.position, None);
            return Ok(None);
        }
        let mut possible: Vec<_> = self
            .signatures
            .contracts
            .traits
            .values()
            .filter(|d| member(d).is_some())
            .map(|d| trait_name(d).text.as_str())
            .collect();
        possible.sort_unstable();
        if !possible.is_empty() {
            return Err(error(
                self.sources,
                name,
                format!(
                    "missing trait bound for '{}': require {owner}: {}",
                    name.text,
                    possible.join(" or ")
                ),
            ));
        }
        Ok(None)
    }
}

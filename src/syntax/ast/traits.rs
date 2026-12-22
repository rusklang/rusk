use super::{Expression, Function, GenericParameter, Lexeme, TypeName};

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) struct TraitBound {
    pub(crate) name: Lexeme,
    pub(crate) arguments: Vec<TypeName>,
    pub(crate) bindings: Vec<(Lexeme, TypeName)>,
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) struct Predicate {
    pub(crate) subject: TypeName,
    pub(crate) bounds: Vec<TraitBound>,
}

#[cfg_attr(test, derive(Debug))]
pub(crate) enum ContractHead {
    Trait {
        name: Lexeme,
        parents: Vec<TraitBound>,
    },
    Impl {
        implemented: Option<TypeName>,
        target: TypeName,
    },
}

#[cfg_attr(test, derive(Debug))]
pub(crate) struct Contract {
    pub(crate) position: crate::source::Position,
    pub(crate) head: ContractHead,
    pub(crate) parameters: Vec<GenericParameter>,
    pub(crate) predicates: Vec<Predicate>,
    pub(crate) items: Vec<AssociatedItem>,
}

#[cfg_attr(test, derive(Debug))]
pub(crate) enum AssociatedItem {
    Type {
        name: Lexeme,
        bounds: Vec<TraitBound>,
        value: Option<TypeName>,
    },
    Constant {
        name: Lexeme,
        ty: TypeName,
        value: Option<Box<Expression>>,
    },
    Function {
        declaration: Box<Function>,
        has_body: bool,
    },
}

impl AssociatedItem {
    pub(crate) fn name(&self) -> &Lexeme {
        match self {
            Self::Type { name, .. } | Self::Constant { name, .. } => name,
            Self::Function { declaration, .. } => &declaration.name,
        }
    }

    pub(crate) fn has_definition(&self) -> bool {
        match self {
            Self::Type { value, .. } => value.is_some(),
            Self::Constant { value, .. } => value.is_some(),
            Self::Function { has_body, .. } => *has_body,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        source::SourceFiles,
        syntax::{
            ast::{Item, Statement},
            parse_file,
        },
    };

    fn parse(source: &str) -> Result<Vec<Item>, String> {
        let mut files = SourceFiles::default();
        let file = files.add("traits.rusk".into(), Some(source.into()));
        parse_file(source, file, &files).map(|f| f.items)
    }

    #[test]
    fn contracts_preserve_bounds_defaults_and_receivers() {
        let items = parse(
            r#"
            #[derive(Ord, Hash)] struct Point { x: Int; }
            trait Combine<T, N: Int>: Sized + Base<T> where T: Eq, {
                type Value: Ord;
                const LENGTH: Int = 2;
                fn push(ref self, x: Self::Value);
                fn clear(self) {}
            }
            impl<T: Eq> Combine<T, 2> for Point where T: Add<T, Output = T> {
                type Value = T;
                fn push(ref self, x: T) {}
            }
            impl Point { fn x(self) -> Int { return self.x; } }
            fn next<I: Iterator>(i: I) -> I::Item where I::Item: Ord + Hash { return i.next(); }
        "#,
        )
        .unwrap();
        let [
            Item::Statement(Statement::TypeDeclaration(record)),
            Item::Contract(tr),
            Item::Contract(implementation),
            Item::Contract(inherent),
            Item::Function(next),
        ] = items.as_slice()
        else {
            panic!("{items:?}")
        };
        assert_eq!(
            record
                .derives
                .iter()
                .map(|d| d.text.as_str())
                .collect::<Vec<_>>(),
            ["Ord", "Hash"]
        );
        assert!(matches!(&tr.head,ContractHead::Trait{parents,..} if parents.len()==2));
        assert_eq!(tr.parameters[1].kind.as_ref().unwrap().text, "Int");
        assert_eq!(tr.predicates[0].bounds[0].name.text, "Eq");
        let AssociatedItem::Function {
            declaration: f,
            has_body,
        } = &tr.items[2]
        else {
            panic!()
        };
        assert!(!has_body);
        assert!(f.parameters[0].by_ref);
        assert_eq!(f.parameters[0].ty.name.text, "Self");
        assert_eq!(f.parameters[1].ty.name.text, "Self::Value");
        assert!(matches!(
            &tr.items[3],
            AssociatedItem::Function { has_body: true, .. }
        ));
        assert_eq!(
            implementation.predicates[0].bounds[0].bindings[0].0.text,
            "Output"
        );
        assert!(matches!(
            &inherent.head,
            ContractHead::Impl {
                implemented: None,
                ..
            }
        ));
        assert_eq!(next.predicates[0].subject.name.text, "I::Item");
        assert_eq!(next.predicates[0].bounds.len(), 2);
        assert_eq!(next.type_parameters[0].bounds[0].name.text, "Iterator");
    }

    #[test]
    fn reject_invalid_contract_syntax() {
        for (source, reason) in [
            ("impl A { fn f(x) {} }", "only self"),
            ("#[deriv(Eq)] enum E { A }", "expected derive"),
            ("fn f<T: Add<Output = T, T>>() {}", "positional argument"),
            ("trait A { fn f(*); }", "expected a named parameter"),
        ] {
            let err = parse(source).unwrap_err();
            assert!(err.contains(reason), "{err}");
        }
    }
}

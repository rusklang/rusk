//! Instantiate inherited associated types in an impl's own parameter scope.
//! The same parent reached by two paths contributes its members only once.
use super::*;
use crate::hir::{Type, types::Constant};
use terms::Constructor;

pub(super) type Members = HashMap<String, Option<TypeName>>;

impl<'a> Contracts<'a> {
    pub(super) fn substitution<'s>(
        &'s self,
        decl: &'s Contract,
        definition: Option<&'s Contract>,
    ) -> substitution::Substitution<'s> {
        let mut subst = substitution::Substitution::new(decl, definition);
        if let ContractHead::Impl {
            implemented: Some(tr),
            ..
        } = &decl.head
        {
            subst.inherited = self.inherited.get(&tr.name.position);
        }
        subst
    }

    pub(super) fn inherited_members(
        &self,
        tr: &'a TypeName,
        definition: &'a Contract,
        head: &[Term],
        params: &[ast::GenericParameter],
        types: &TypeBindings<'_>,
        sources: &SourceFiles,
    ) -> Result<Members, String> {
        let mut result = Members::new();
        if !matches!(&definition.head, ContractHead::Trait {parents,..} if !parents.is_empty()) {
            return Ok(result);
        }
        let mut bounds = vec![Requirement {
            at: tr.name.clone(),
            goal: solve::Goal {
                trait_id: trait_name(definition).position,
                arguments: head.to_vec(),
                associated: Vec::new(),
            },
        }];
        self.expand_parents(&mut bounds, 0, types, sources)?;
        let mut seen = HashSet::new();
        let mut budget = 16384;
        for parent in bounds.into_iter().skip(1) {
            let goal = parent.goal;
            if goal.arguments[0] != head[0] || !seen.insert((goal.trait_id, goal.arguments.clone()))
            {
                continue;
            }
            let Some(family) = self.implementations.get(&goal.trait_id) else {
                continue;
            };
            for imp in family {
                let Some(bindings) = imp.rule.matches(&goal.arguments) else {
                    continue;
                };
                for (name, value) in &imp.rule.associated {
                    let ty = value.substitute(&bindings);
                    if !ty.within_budget(&mut budget, 0) {
                        return Err(error(
                            sources,
                            &tr.name,
                            "inherited associated type expansion limit exceeded",
                        ));
                    }
                    let Some(value) = syntax(&ty, params, &tr.name) else {
                        continue;
                    };
                    result
                        .entry(name.clone())
                        .and_modify(|entry| *entry = None)
                        .or_insert(Some(value));
                }
            }
        }
        Ok(result)
    }
}

// Method indexing consumes syntax. Keep the child's parameter names, even
// when the parent implementation used a different spelling or argument order.
fn syntax(term: &Term, params: &[ast::GenericParameter], at: &Lexeme) -> Option<TypeName> {
    let mut name = at.clone();
    let mut arguments = Vec::new();
    name.text = match term {
        Term::Lambda(_) | Term::Result(_) | Term::Constant(Constant::Symbol(..)) => return None,
        Term::Variable(id) => params
            .iter()
            .find(|p| p.name.position == *id)?
            .name
            .text
            .clone(),
        Term::Constant(Constant::Int(n)) => n.to_string(),
        Term::Constant(Constant::Bool(b)) => b.to_string(),
        Term::Atom(t) => match t {
            Type::Enum(e) => e.name.clone(),
            Type::Unit => "Unit".into(),
            Type::Bool => "Bool".into(),
            Type::Char => "Char".into(),
            Type::Str => "Str".into(),
            Type::Int => "Int".into(),
            Type::Int128 => "Int128".into(),
            Type::Float => "Float".into(),
            _ => return None,
        },
        Term::Composite(kind, fields) => {
            arguments = fields
                .iter()
                .map(|f| syntax(f, params, at))
                .collect::<Option<_>>()?;
            match kind {
                Constructor::Record(r) => r.name.clone(),
                Constructor::Vector => "Vec".into(),
                Constructor::Tuple => "Tuple".into(),
                Constructor::Option => "Option".into(),
                Constructor::Associated(..) => return None,
            }
        }
    };
    Some(TypeName { name, arguments })
}

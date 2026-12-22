//! Prove operator requirements using the declared bounds before specialization.
use super::*;
use crate::hir::IntegerOp;
use terms::Constructor;

impl Body<'_> {
    pub(super) fn check_comparison(
        &self,
        left: Option<&Term>,
        operator: &Lexeme,
        right: Option<&Term>,
        provider: &str,
    ) -> Result<(), String> {
        // A comparison always requires the trait on the operand type, even
        // when the other expression has no symbolic type (e.g. a literal).
        let Some(ty) = [left, right]
            .into_iter()
            .flatten()
            .find(|ty| !ty.bound_by(&HashMap::new()))
        else {
            return Ok(());
        };
        self.check_operator(ty, operator, provider)
    }

    pub(super) fn check_operator(
        &self,
        ty: &Term,
        operator: &Lexeme,
        provider: &str,
    ) -> Result<(), String> {
        let owner = self.owner_name(ty);
        if owner
            .as_ref()
            .and_then(|s| self.bounds.get(s))
            .is_some_and(|bounds| bounds.iter().any(|def| trait_name(def).text == provider))
        {
            return Ok(());
        }
        self.prove_operator(ty, None, operator, provider)
            .map(|_| ())
    }

    fn operand_name(&self, t: &Term) -> String {
        match t {
            Term::Atom(ty) => format!("{ty:?}"),
            Term::Composite(Constructor::Vector, args) => {
                format!("Vec<{}>", self.operand_name(&args[0]))
            }
            Term::Composite(Constructor::Option, args) => {
                format!("Option<{}>", self.operand_name(&args[0]))
            }
            _ => self.owner_name(t).unwrap_or_else(|| "_".into()),
        }
    }

    pub(super) fn binary(
        &self,
        op: IntegerOp,
        position: Position,
        update: bool,
        left: Option<Term>,
        right: Option<Term>,
    ) -> Result<Option<Term>, String> {
        let (Some(contract), Some(left), Some(right)) = (op.contract(), left, right) else {
            return Ok(None);
        };
        if left.bound_by(&HashMap::new()) && right.bound_by(&HashMap::new()) {
            return Ok(None);
        }
        let (provider, text) = if update {
            (contract.update.0, format!("{}=", contract.symbol))
        } else {
            (contract.binary.0, contract.symbol.to_owned())
        };
        let operator = Lexeme { position, text };
        let goal = self.prove_operator(&left, Some(&right), &operator, provider)?;
        Ok(if update {
            Some(left)
        } else {
            goal.map(|g| {
                Term::Composite(
                    Constructor::Associated(g.trait_id, "Output".into()),
                    g.arguments,
                )
            })
        })
    }

    fn prove_operator(
        &self,
        ty: &Term,
        rhs: Option<&Term>,
        operator: &Lexeme,
        provider: &str,
    ) -> Result<Option<solve::Goal>, String> {
        let contracts = &self.signatures.contracts;
        let Some(trait_id) = contracts.trait_id(provider) else {
            return Ok(None);
        };
        let goal = solve::Goal {
            trait_id,
            arguments: std::iter::once(ty).chain(rhs).cloned().collect(),
            associated: vec![],
        };
        contracts
            .prove(
                goal.clone(),
                &mut Vec::new(),
                &self.decl.requirements,
                self.sources,
            )
            .map_err(|reason| {
                let arg = rhs
                    .map(|r| format!("<{}>", self.operand_name(r)))
                    .unwrap_or_default();
                let required = format!("{}: {provider}{arg}", self.operand_name(ty));
                let description = format!(
                    "operator '{}' requires '{}' in generic function '{}'",
                    operator.text, required, self.decl.function.name.text
                );
                format!("{}\n{reason}", error(self.sources, operator, description))
            })?;
        Ok(Some(goal))
    }
}

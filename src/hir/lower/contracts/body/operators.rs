//! Prove operator requirements using the declared bounds before specialization.
use super::*;
use crate::hir::IntegerOp;
use terms::Constructor;

impl Body<'_> {
    pub(super) fn check_comparison(
        &self,
        left: (&ast::Expression, Option<&Term>),
        operator: &Lexeme,
        right: (&ast::Expression, Option<&Term>),
        provider: &str,
    ) -> Result<(), String> {
        // A comparison always requires the trait on the operand type, even
        // when the other expression has no symbolic type (e.g. a literal).
        let Some(ty) = [left.1, right.1]
            .into_iter()
            .flatten()
            .find(|ty| !ty.bound_by(&HashMap::new()))
        else {
            return Ok(());
        };
        self.check_operator(ty, operator, provider)?;
        if let (Some(a), Some(b)) = (left.1, right.1)
            && !values::compatible(left.0, b, a)
        {
            self.check_known_type(right.0, Some(a), Some(b))
                .map_err(|why| {
                    format!(
                        "{}\n{why}",
                        error(
                            self.sources,
                            operator,
                            format!("'{}' requires operands of the same type", operator.text)
                        )
                    )
                })?;
        }
        Ok(())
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

    pub(super) fn iteration_item(
        &mut self,
        expr: &ast::Expression,
        ty: Term,
    ) -> Result<Option<Term>, String> {
        if let Term::Composite(Constructor::Vector, mut items) = ty {
            return Ok(items.pop());
        }
        if ty.bound_by(&HashMap::new()) {
            return Ok(None);
        }
        let site = Lexeme {
            text: "for".into(),
            position: expr.position(),
        };
        let provider = if let Err(reason) = self.check_operator(&ty, &site, "IntoIterator") {
            if !matches!(expr, ast::Expression::Name(_)) {
                return Err(reason);
            }
            self.check_operator(&ty, &site, "IntoIteratorMut")
                .map_err(|other| format!("{reason}\n{other}"))?;
            if let Some(id) = self.signatures.contracts.trait_id("IntoIteratorMut") {
                self.dispatch.fixed.insert(site.position, Target::Trait(id));
            }
            "IntoIteratorMut"
        } else {
            "IntoIterator"
        };
        let contracts = &self.signatures.contracts;
        let Some(mut item) = contracts.item_projection(ty, provider) else {
            return Ok(None);
        };
        contracts.normalize_term(&mut item, &self.decl.requirements, self.sources)?;
        Ok(Some(item))
    }

    pub(super) fn check_reader(
        &self,
        name: &Lexeme,
        mut ty: &Term,
        depth: usize,
    ) -> Result<(), String> {
        for _ in 0..depth {
            // A configured reader consumes the remaining arguments itself.
            let Term::Composite(terms::Constructor::Vector, items) = ty else {
                return Ok(());
            };
            ty = &items[0];
        }
        if ty.bound_by(&HashMap::new()) {
            return Ok(());
        }
        let site = Lexeme {
            text: "read".into(),
            position: name.position,
        };
        self.check_operator(ty, &site, "Readable")
    }

    pub(super) fn check_writer(&mut self, expr: &ast::Expression, ty: &Term) -> Result<(), String> {
        if ty.bound_by(&HashMap::new()) {
            return Ok(());
        }
        let site = Lexeme {
            text: "write".into(),
            position: expr.position(),
        };
        if let Err(primary) = self.check_operator(ty, &site, "Writable") {
            if !matches!(expr, ast::Expression::Name(_)) {
                return Err(primary);
            }
            self.check_operator(ty, &site, "WritableMut")
                .map_err(|why| format!("{primary}\n{why}"))?;
            if let Some(id) = self.signatures.contracts.trait_id("WritableMut") {
                self.dispatch.fixed.insert(site.position, Target::Trait(id));
            }
        }
        Ok(())
    }

    pub(super) fn condition_type(
        &self,
        expr: &ast::Expression,
        ty: Option<&Term>,
    ) -> Result<(), String> {
        if let Some(ty) = ty
            && !ty.bound_by(&HashMap::new())
        {
            let site = Lexeme {
                text: "condition".into(),
                position: expr.position(),
            };
            self.check_operator(ty, &site, "Truth")?;
        }
        Ok(())
    }

    pub(super) fn logical_not(
        &mut self,
        ty: Term,
        operator: &Lexeme,
    ) -> Result<Option<Term>, String> {
        if ty.bound_by(&HashMap::new()) {
            return Ok(None);
        }
        let contracts = &self.signatures.contracts;
        if let Err(primary) = self.check_operator(&ty, operator, "Not") {
            self.check_operator(&ty, operator, "Truth")
                .map_err(|why| format!("{primary}\n{why}"))?;
            if let Some(id) = contracts.trait_id("Truth") {
                self.dispatch
                    .fixed
                    .insert(operator.position, Target::Trait(id));
            }
            return Ok(Some(Term::Atom(crate::hir::Type::Bool)));
        }
        Ok(contracts
            .trait_id("Not")
            .map(|id| Term::Composite(Constructor::Associated(id, "Output".into()), vec![ty])))
    }

    pub(super) fn binary(
        &mut self,
        op: IntegerOp,
        position: Position,
        update: bool,
        left: Option<Term>,
        right: Option<Term>,
    ) -> Result<Option<Term>, String> {
        let contract = op.contract();
        let (Some(left), Some(right)) = (left, right) else {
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
        let goal = match self.prove_operator(&left, Some(&right), &operator, provider) {
            Ok(goal) => goal,
            Err(primary) if left == right && op.ordered_method(update).is_some() => {
                self.check_operator(&left, &operator, "PartialOrd")
                    .map_err(|why| format!("{primary}\n{why}"))?;
                // A T: PartialOrd body must keep using the declared order even
                // if its eventual concrete type defines an unrelated Min/Max.
                if let Some(id) = self.signatures.contracts.trait_id("PartialOrd") {
                    self.dispatch.fixed.insert(position, Target::Trait(id));
                }
                return Ok(Some(left));
            }
            Err(why) => return Err(why),
        };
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

    pub(super) fn prove_operator(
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
                let kind = if provider == "Callable" {
                    "call to"
                } else {
                    "operator"
                };
                let description = format!(
                    "{kind} '{}' requires '{}' in generic function '{}'",
                    operator.text, required, self.decl.function.name.text
                );
                format!("{}\n{reason}", error(self.sources, operator, description))
            })?;
        Ok(Some(goal))
    }
}

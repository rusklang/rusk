use super::*;
use crate::hir::{
    thir::generics::{ArgumentPattern, Pattern},
    types::{Constant, FunctionFamily, RecordType},
};

impl Folder<'_, '_> {
    pub(super) fn record(&self, id: usize) -> usize {
        if (self.body.first_record..self.body.first_record + self.body.records.len()).contains(&id)
        {
            self.records + (id - self.body.first_record)
        } else {
            id
        }
    }

    fn definition(&self, def: &mut Rc<RecordType>) {
        let id = self.record(def.id);
        if id != def.id {
            Rc::make_mut(def).id = id;
        }
    }

    pub(super) fn constant(&self, c: &mut Constant) -> Result<(), String> {
        if let Constant::Symbol(s, _) = c {
            let GenericArgument::Constant(value) =
                self.root
                    .signatures
                    .contracts
                    .substitute(s, &self.args, self.root.sources)?
            else {
                unreachable!()
            };
            *c = value;
        }
        Ok(())
    }

    pub(super) fn arguments(&self, arguments: &mut [GenericArgument]) -> Result<(), String> {
        for a in arguments {
            match a {
                GenericArgument::Type(ty) => self.ty(ty)?,
                GenericArgument::Constant(c) => self.constant(c)?,
            }
        }
        Ok(())
    }

    pub(super) fn family(&self, f: &mut Rc<FunctionFamily>) -> Result<(), String> {
        if !f.arguments.is_empty() {
            self.arguments(&mut Rc::make_mut(f).arguments)?
        }
        Ok(())
    }

    pub(super) fn ty(&self, ty: &mut Type) -> Result<(), String> {
        match ty {
            Type::Rigid(s) => {
                let GenericArgument::Type(resolved) =
                    self.root
                        .signatures
                        .contracts
                        .substitute(s, &self.args, self.root.sources)?
                else {
                    unreachable!()
                };
                *ty = resolved;
            }
            Type::Tuple(items) => {
                for t in Rc::make_mut(items) {
                    self.ty(t)?
                }
            }
            Type::Record {
                definition,
                arguments,
            } => {
                self.definition(definition);
                self.arguments(Rc::make_mut(arguments))?;
            }
            Type::Option(t) | Type::Vector(t) => self.ty(Rc::make_mut(t))?,
            Type::Function(f) => self.family(f)?,
            _ => {}
        }
        Ok(())
    }

    pub(super) fn field(&self, pattern: &mut Pattern) -> Result<(), String> {
        match pattern {
            Pattern::Concrete(ty) => self.ty(ty)?,
            Pattern::Aggregate { record, fields, .. } => {
                if let Some(def) = record {
                    self.definition(def)
                }
                for arg in fields {
                    match arg {
                        ArgumentPattern::Type(p) => self.field(p)?,
                        ArgumentPattern::Constant(c) => self.constant(c)?,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

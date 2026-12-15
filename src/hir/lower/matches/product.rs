use super::{Literal, Pattern, Type, Value};
use std::collections::HashSet;

// Rows are products of constraints. Specializing a column keeps the other
// columns together, so coverage of (true, x) never loses its dependence on x.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) enum Head {
    Variant(usize, Type),
    Fields(Vec<Type>),
    Some,
    None,
    Literal(Literal),
}

#[derive(Clone)]
pub(super) enum Cell {
    Any,
    Constructor(Head, Vec<Cell>),
    Or(Vec<Cell>),
}

impl Cell {
    pub(super) fn from_pattern(p: &Pattern) -> Self {
        match p {
            Pattern::Bind(_) | Pattern::Wildcard => Self::Any,
            Pattern::Variant {
                index,
                element,
                inner,
            } => Self::Constructor(
                Head::Variant(*index, element.clone()),
                vec![Self::from_pattern(inner)],
            ),
            Pattern::Some(p) => Self::Constructor(Head::Some, vec![Self::from_pattern(p)]),
            Pattern::None => Self::Constructor(Head::None, vec![]),
            Pattern::Fields(items) => Self::Constructor(
                Head::Fields(items.iter().map(|(ty, _)| ty.clone()).collect()),
                items.iter().map(|(_, p)| Self::from_pattern(p)).collect(),
            ),
            Pattern::Or(ps) => Self::Or(ps.iter().map(Self::from_pattern).collect()),
            Pattern::Literal(v) => Self::Constructor(
                Head::Literal(match v.as_ref() {
                    Value::Variant { index, .. } => Literal::Variant(*index),
                    Value::Int(n) => Literal::Int((*n).into()),
                    Value::Int128(n) => Literal::Int(*n),
                    Value::Float(n) => Literal::Float(if *n == 0.0 { 0 } else { n.to_bits() }),
                    Value::Char(c) => Literal::Char(*c),
                    Value::Bool(b) => Literal::Bool(*b),
                    Value::Str { bytes, .. } => Literal::Str(bytes.clone()),
                    _ => unreachable!("typed literal"),
                }),
                vec![],
            ),
        }
    }

    fn alternatives(&self, f: &mut impl FnMut(&Self)) {
        if let Self::Or(items) = self {
            for item in items {
                item.alternatives(f);
            }
        } else {
            f(self);
        }
    }
}

fn children(head: &Head, ty: &Type) -> Vec<Type> {
    match (head, ty) {
        (Head::Variant(_, element), _) => vec![element.clone()],
        (Head::Fields(items), _) => items.clone(),
        (Head::Some, Type::Option(item)) => vec![(**item).clone()],
        _ => Vec::new(),
    }
}

pub(super) fn useful(
    rows: &[Vec<Cell>],
    candidate: &[Cell],
    types: &[Type],
) -> Result<bool, &'static str> {
    // Share one budget across all alternatives of a single usefulness query.
    search(rows, candidate, types, &mut 100_000, 0)
}

fn search(
    rows: &[Vec<Cell>],
    candidate: &[Cell],
    types: &[Type],
    budget: &mut usize,
    depth: usize,
) -> Result<bool, &'static str> {
    if candidate.is_empty() {
        return Ok(rows.is_empty());
    }
    if *budget == 0 || depth >= 256 {
        return Err("pattern analysis limit exceeded");
    }
    *budget -= 1;
    if rows.is_empty() {
        return Ok(true);
    }
    let (first, rest) = candidate.split_first().unwrap();
    if rows
        .iter()
        .any(|row| row.iter().all(|c| matches!(c, Cell::Any)))
    {
        return Ok(false);
    }
    let (ty, tail) = types.split_first().expect("typed pattern column");
    let specialize = |head: &Head, fields: &[Cell], budget: &mut usize| {
        let mut specialized = Vec::new();
        for row in rows {
            row[0].alternatives(&mut |cell| {
                let mut prefix = match cell {
                    Cell::Any => vec![Cell::Any; fields.len()],
                    Cell::Constructor(h, ps) if h == head => ps.clone(),
                    _ => return,
                };
                prefix.extend_from_slice(&row[1..]);
                specialized.push(prefix);
            });
        }
        let mut query = fields.to_vec();
        query.extend_from_slice(rest);
        let mut columns = children(head, ty);
        columns.extend_from_slice(tail);
        search(&specialized, &query, &columns, budget, depth + 1)
    };
    match first {
        Cell::Constructor(head, fields) => specialize(head, fields, budget),
        Cell::Or(items) => {
            for p in items {
                let mut q = vec![p.clone()];
                q.extend_from_slice(rest);
                if search(rows, &q, types, budget, depth + 1)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        Cell::Any => {
            // Stable traversal keeps short-circuiting at the budget boundary deterministic.
            let mut seen = HashSet::new();
            let mut heads = Vec::new();
            let mut defaults = Vec::new();
            for row in rows {
                row[0].alternatives(&mut |c| match c {
                    Cell::Any => defaults.push(row[1..].to_vec()),
                    Cell::Constructor(h, _) => {
                        if seen.insert(h.clone()) {
                            heads.push(h.clone());
                        }
                    }
                    Cell::Or(_) => unreachable!(),
                });
            }
            let total = match ty {
                Type::Tuple(_) => 1,
                Type::Option(_) | Type::Bool => 2,
                Type::Record { definition, .. } if !definition.variants.is_empty() => {
                    definition.variants.len()
                }
                Type::Record { .. } => 1,
                Type::Enum(e) => e.variants.len(),
                Type::Char => 128,
                _ => usize::MAX,
            };
            if heads.len() < total {
                return search(&defaults, rest, tail, budget, depth + 1);
            }
            for h in &heads {
                if specialize(h, &vec![Cell::Any; children(h, ty).len()], budget)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
    }
}

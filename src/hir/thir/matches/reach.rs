//! Evaluate only facts visible in the typed subject. A field or payload
//! may itself be unknown. Its expression still runs as part of the subject.
use super::{ArmReach, Literal, Pattern, Value, value_flow};

pub(super) fn classify(
    subject: &Value,
    pattern: &Pattern,
    guard: Option<&Value>,
    remaining: &mut bool,
) -> ArmReach {
    if !*remaining || matches!(guard, Some(Value::Bool(false))) {
        return ArmReach::Never;
    }
    let matched = accepts(pattern, subject);
    if matched == Some(false) {
        return ArmReach::Never;
    }
    let transfers = guard.is_some_and(|v| !value_flow(v).next);
    if matched == Some(true) && (matches!(guard, None | Some(Value::Bool(true))) || transfers) {
        *remaining = false;
    }
    if transfers {
        ArmReach::GuardOnly
    } else {
        ArmReach::Body
    }
}

fn accepts(pattern: &Pattern, subject: &Value) -> Option<bool> {
    match (pattern, subject) {
        (Pattern::Wildcard | Pattern::Bind(_), _) => Some(true),
        (Pattern::Or(items), _) => combine(items.iter().map(|p| accepts(p, subject)), true),
        (Pattern::Fields(items), Value::Record { fields, .. }) => combine(
            items.iter().enumerate().map(|(i, (_, p))| {
                let (_, v) = fields.iter().find(|(index, _)| *index == i)?;
                accepts(p, v)
            }),
            false,
        ),
        (Pattern::None, Value::Optional { value, .. }) => Some(value.is_none()),
        (Pattern::Some(inner), Value::Optional { value, .. }) => payload(inner, value),
        (Pattern::Variant { index, inner, .. }, Value::Record { fields, .. }) => {
            let (_, Value::Optional { value, .. }) = fields.iter().find(|(i, _)| i == index)?
            else {
                return None;
            };
            payload(inner, value)
        }
        (Pattern::Literal(value), _) => Some(Literal::read(value)? == Literal::read(subject)?),
        _ => None,
    }
}

fn payload(pattern: &Pattern, value: &Option<Box<Value>>) -> Option<bool> {
    match value {
        Some(v) => accepts(pattern, v),
        None => Some(false),
    }
}

// A single match decides an alternative, a single mismatch a product.
fn combine(items: impl Iterator<Item = Option<bool>>, decisive: bool) -> Option<bool> {
    let mut result = Some(!decisive);
    for item in items {
        if item == Some(decisive) {
            return item;
        }
        if item.is_none() {
            result = None;
        }
    }
    result
}

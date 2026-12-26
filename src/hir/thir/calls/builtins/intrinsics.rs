//! Metadata and numeric operations private to the bundled standard library.
use super::*;
use crate::types::BitCount;

// Unrecognized signatures leave the arguments available to overload fallback.
pub(super) fn lower(
    builtin: &str,
    expression: &ast::Call,
    lowered: &mut std::vec::IntoIter<Value>,
    locals: &[Type],
    context: &Lowering<'_, '_>,
) -> Result<Option<Value>, String> {
    let sources = context.sources;
    let name = &expression.name;
    match (builtin, expression.arguments.as_slice()) {
        ("__compiler_version__" | "__compiler_source_url__" | "__compiler_revision__", []) => {
            let text = match builtin {
                "__compiler_version__" => crate::metadata::VERSION,
                "__compiler_source_url__" => crate::metadata::SOURCE_URL,
                _ => crate::metadata::REVISION,
            };
            Ok(Some(Value::Str {
                bytes: text.as_bytes().to_vec(),
                position: name.position,
            }))
        }
        ("__compiler_modified__", []) => Ok(Some(Value::Bool(crate::metadata::MODIFIED))),
        ("__float_bits__" | "__float_from_bits__", [_]) => {
            let value = lowered.next().expect("arity checked");
            let (input, result) = if builtin == "__float_bits__" {
                (Type::Float, Type::Int)
            } else {
                (Type::Int, Type::Float)
            };
            if value.ty(locals) != input {
                return Err(error(sources, name, format!("expected {input:?}")));
            }
            Ok(Some(Value::FloatBits {
                value: Box::new(value),
                result,
            }))
        }
        ("__overflowing_add__" | "__overflowing_sub__" | "__overflowing_mul__", [_, _]) => {
            use crate::types::CheckedOp;
            let left = lowered.next().expect("arity checked");
            let right = lowered.next().expect("arity checked");
            let ty = left.ty(locals);
            if !matches!(ty, Type::Int | Type::Int128) || right.ty(locals) != ty {
                return Err(error(
                    sources,
                    name,
                    "expected two integers of the same type",
                ));
            }
            let op = match builtin {
                "__overflowing_add__" => CheckedOp::Add,
                "__overflowing_sub__" => CheckedOp::Subtract,
                "__overflowing_mul__" => CheckedOp::Multiply,
                _ => unreachable!(),
            };
            Ok(Some(Value::Overflowing {
                op,
                left: Box::new(left),
                right: Box::new(right),
                result: Type::Tuple(vec![ty, Type::Bool].into()),
            }))
        }
        ("__popcount__" | "__trailing_zeros__" | "__leading_zeros__", [argument]) => {
            let value = require_type(
                lowered.next().unwrap(),
                Type::Int,
                locals,
                argument.position(),
                context,
                "bit count expects an Int",
            )?;
            let op = match builtin {
                "__popcount__" => BitCount::Ones,
                "__trailing_zeros__" => BitCount::TrailingZeros,
                "__leading_zeros__" => BitCount::LeadingZeros,
                _ => unreachable!(),
            };
            Ok(Some(Value::CountBits(op, Box::new(value))))
        }
        ("__float_from_integer__", [_]) => {
            let value = lowered.next().expect("arity checked");
            if !matches!(value.ty(locals), Type::Int | Type::Int128) {
                return Err(error(sources, name, "expected an integer"));
            }
            Ok(Some(Value::Convert {
                value: Box::new(value),
                result: Type::Float,
                position: name.position,
            }))
        }
        _ => Ok(None),
    }
}

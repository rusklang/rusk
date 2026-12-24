use super::*;

pub(super) fn emit_operation(
    output: &mut String,
    operation: &Operation,
    owner: &Function,
    functions: &[Function],
    sources: &SourceFiles,
) {
    let locals = &owner.locals;
    match operation {
        Operation::AbsentRecord {
            destination: LocalId(dst),
        } => writeln!(output, "    v{dst} = {{}};"),
        Operation::RecordPresence {
            destination: LocalId(dst),
            record,
        } => writeln!(
            output,
            "    v{dst} = {}.value != nullptr;",
            sequence_path(record)
        ),
        Operation::Record {
            destination: LocalId(dst),
            fields,
        } => {
            let Type::Record(id) = locals[*dst] else {
                unreachable!()
            };
            let args = fields
                .iter()
                .map(|&field| operand(field))
                .collect::<Vec<_>>()
                .join(", ");
            writeln!(
                output,
                "    v{dst} = record_box<Record{id}>(Record{id}{{{args}}});"
            )
        }
        Operation::FieldLoad {
            destination: LocalId(dst),
            record,
            index,
        } => writeln!(output, "    v{dst} = {}->f{index};", sequence_path(record)),
        Operation::FieldStore {
            record,
            index,
            value,
        } => writeln!(
            output,
            "    {}->f{index} = {};",
            sequence_path(record),
            operand(*value)
        ),
        Operation::Move {
            destination: LocalId(dst),
            source: LocalId(src),
        } => writeln!(output, "    v{dst} = std::move(v{src});"),
        Operation::Assign {
            destination: LocalId(dst),
            value,
        } => {
            writeln!(output, "    v{dst} = {};", operand(*value))
        }
        Operation::Binary {
            destination: LocalId(dst),
            op,
            left,
            right,
        } => {
            writeln!(output, "    v{dst} = {};", binary(*op, *left, *right))
        }
        Operation::CountBits {
            destination: LocalId(dst),
            op,
            value,
        } => {
            let function = match op {
                BitCount::Ones => "std::popcount",
                BitCount::TrailingZeros => "std::countr_zero",
                BitCount::LeadingZeros => "std::countl_zero",
            };
            writeln!(
                output,
                "    v{dst} = {function}(bits({}));",
                operand(*value)
            )
        }
        Operation::CheckedBinary {
            destination: LocalId(dst),
            overflow: LocalId(flag),
            op,
            left,
            right,
        } => {
            let helper = match op {
                CheckedOp::Add => "checked_add",
                CheckedOp::Subtract => "checked_sub",
                CheckedOp::Multiply => "checked_mul",
            };
            writeln!(
                output,
                "    std::tie(v{dst}, v{flag}) = {helper}({}, {});",
                operand(*left),
                operand(*right)
            )
        }
        Operation::BitCast {
            destination: LocalId(dst),
            value,
        } => writeln!(
            output,
            "    v{dst} = std::bit_cast<{}>({});",
            type_name(locals[*dst]),
            operand(*value)
        ),
        Operation::NumericCast {
            destination: LocalId(dst),
            value,
        } => writeln!(
            output,
            "    v{dst} = static_cast<{}>({});",
            type_name(locals[*dst]),
            operand(*value)
        ),
        Operation::ZeroExtendToInt {
            destination: LocalId(dst),
            value,
        } => writeln!(
            output,
            "    v{dst} = static_cast<i64>({});",
            operand(*value)
        ),
        Operation::TruncateToChar {
            destination: LocalId(dst),
            value,
        } => {
            writeln!(
                output,
                "    v{dst} = static_cast<byte>({});",
                operand(*value)
            )
        }
        Operation::Call {
            position,
            destination,
            function: FunctionId(id),
            arguments,
        } => {
            output.push_str("    ");
            if let Some(LocalId(dst)) = destination {
                write!(output, "v{dst} = ").unwrap();
            }
            write!(output, "fn{id}(").unwrap();
            for (index, argument) in arguments.iter().enumerate() {
                if index > 0 {
                    output.push_str(", ");
                }
                match *argument {
                    CallArgument::Value(value) if value.ty(locals).owned() => {
                        write!(output, "std::move({})", operand(value)).unwrap();
                    }
                    CallArgument::Value(value) => output.push_str(&operand(value)),
                    CallArgument::PathRef(ref path) => output.push_str(&sequence_path(path)),
                    CallArgument::FieldRef {
                        root: LocalId(root),
                        index,
                        ..
                    } => write!(output, "v{root}->f{index}").unwrap(),
                    CallArgument::Ref(LocalId(local)) => write!(output, "v{local}").unwrap(),
                }
            }
            if functions[*id].track_caller {
                if !arguments.is_empty() {
                    output.push_str(", ");
                }
                output.push_str(&location(
                    owner,
                    position.expect("library call site"),
                    sources,
                ));
            }
            writeln!(output, ");")
        }
        Operation::Select {
            destination: LocalId(dst),
            condition,
            if_true,
            if_false,
        } => {
            writeln!(
                output,
                "    v{dst} = {} ? {} : {};",
                operand(*condition),
                operand(*if_true),
                operand(*if_false)
            )
        }
        Operation::VectorAllocate {
            destination: LocalId(dst),
            length,
            failed: LocalId(flag),
        } => {
            writeln!(
                output,
                "    v{flag} = allocate(v{dst}, {});",
                operand(*length)
            )
        }
        Operation::VectorPush {
            vector,
            value,
            failed: LocalId(flag),
        } => {
            writeln!(
                output,
                "    v{flag} = append({}, {});",
                sequence_path(vector),
                operand(*value)
            )
        }
        Operation::VectorSetLength { vector, length } => {
            writeln!(
                output,
                "    {}.resize(static_cast<std::size_t>({}));",
                sequence_path(vector),
                operand(*length)
            )
        }
        Operation::VectorLength {
            destination: LocalId(dst),
            vector,
        } => {
            writeln!(
                output,
                "    v{dst} = static_cast<i64>({}.size());",
                sequence_path(vector)
            )
        }
        Operation::VectorLoad {
            destination: LocalId(dst),
            vector,
            index,
        } => {
            writeln!(
                output,
                "    v{dst} = {}[static_cast<std::size_t>({})];",
                sequence_path(vector),
                operand(*index)
            )
        }
        Operation::VectorStore {
            vector,
            index,
            value,
        } => {
            writeln!(
                output,
                "    {}[static_cast<std::size_t>({})] = {};",
                sequence_path(vector),
                operand(*index),
                operand(*value)
            )
        }
        Operation::Write(value) => {
            let value = match *value {
                CharOperand::Constant(value) => Operand::Char(value),
                CharOperand::Local(local) => Operand::Local(local),
            };
            writeln!(output, "    std::putchar({});", operand(value))
        }
        Operation::FlushOutput => writeln!(output, "    std::fflush(stdout);"),
        Operation::HasToken {
            destination: LocalId(dst),
        } => writeln!(output, "    v{dst} = (pending_byte = first_byte()) != EOF;"),
        Operation::ReadNonspaceByte {
            destination: LocalId(dst),
        } => writeln!(output, "    v{dst} = first_byte();"),
        Operation::ReadStr {
            line,
            destination: LocalId(dst),
            status: LocalId(status),
        } => {
            writeln!(
                output,
                "    std::tie(v{dst}, v{status}) = read_str({line});"
            )
        }
        Operation::ReadInt {
            destination: LocalId(dst),
            status: LocalId(status),
        } => {
            writeln!(output, "    std::tie(v{dst}, v{status}) = read_int();")
        }
    }
    .unwrap();
}

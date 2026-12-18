use super::{Operation, Program, Type, vector};

pub(super) fn emit(ir: &mut String, program: &Program) {
    if !program.records.is_empty()
        || std::iter::once(&program.entry)
            .chain(&program.functions)
            .any(|function| function.locals.iter().any(|ty| ty.owned()))
    {
        vector::emit(ir);
        if !program.records.is_empty()
            || std::iter::once(&program.entry)
                .chain(&program.functions)
                .flat_map(|f| &f.locals)
                .any(|ty| {
                    ty.sequence_element()
                        .and_then(Type::sequence_element)
                        .is_some()
                })
        {
            ir.push_str(
                &include_str!("nested_vectors.ll")
                    .replace("PTR_WIDTH", &size_of::<usize>().to_string()),
            );
        }
    }
    let mut reads_char = false;
    let mut reads_integer = false;
    let mut reads_string = false;
    for operation in std::iter::once(&program.entry)
        .chain(&program.functions)
        .flat_map(|function| &function.blocks)
        .flat_map(|block| &block.operations)
    {
        reads_char |= matches!(
            operation,
            Operation::ReadNonspaceByte { .. } | Operation::HasToken { .. }
        );
        reads_integer |= matches!(operation, Operation::ReadInt { .. });
        reads_string |= matches!(operation, Operation::ReadStr { .. });
    }
    if reads_char || reads_integer || reads_string {
        ir.push('\n');
        ir.push_str(include_str!("input.ll"));
    }
    if reads_integer {
        ir.push_str(include_str!("integer_input.ll"));
    }
    if reads_string {
        ir.push_str(include_str!("string_input.ll"));
    }
}

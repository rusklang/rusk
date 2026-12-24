use super::*;

pub(super) fn signature(output: &mut String, name: &str, function: &Function) {
    let result = function
        .return_type
        .map_or_else(|| "void".to_owned(), type_name);
    write!(output, "static {result} {name}(").unwrap();
    for (index, ty) in function.parameter_types().iter().enumerate() {
        if index > 0 {
            output.push_str(", ");
        }
        let reference = if function.borrowed_parameters.get(index) == Some(&true) {
            " const&"
        } else if function.is_ref_parameter(index) {
            "&"
        } else {
            ""
        };
        write!(output, "{}{reference} v{index}", type_name(*ty)).unwrap();
    }
    if function.track_caller {
        if !function.parameter_types().is_empty() {
            output.push_str(", ");
        }
        output.push_str("[[maybe_unused]] const char* caller");
    }
    output.push(')');
}

pub(super) fn emit_function(
    output: &mut String,
    name: &str,
    function: &Function,
    sources: &SourceFiles,
    functions: &[Function],
) {
    output.push('\n');
    signature(output, name, function);
    output.push_str(" {\n");
    for (index, ty) in function
        .locals
        .iter()
        .enumerate()
        .skip(function.parameter_types().len())
    {
        writeln!(
            output,
            "    [[maybe_unused]] {} v{index}{{}};",
            type_name(*ty)
        )
        .unwrap();
    }
    let mut labels = vec![false; function.blocks.len()];
    for (index, block) in function.blocks.iter().enumerate() {
        match block.terminator {
            Terminator::Jump(BlockId(target)) if target != index + 1 => labels[target] = true,
            Terminator::Branch {
                if_true, if_false, ..
            } => {
                labels[if_true.0] = true;
                labels[if_false.0] = true;
            }
            _ => {}
        }
    }
    for (index, block) in function.blocks.iter().enumerate() {
        if labels[index] {
            writeln!(output, "bb{index}:").unwrap();
        }
        for operation in &block.operations {
            emit_operation(output, operation, function, functions, sources);
        }
        match &block.terminator {
            Terminator::Unreachable => writeln!(output, "    std::abort();"),
            Terminator::Return(Some(value)) => writeln!(output, "    return {};", operand(*value)),
            Terminator::Return(None) => writeln!(output, "    return;"),
            Terminator::Fail(error) => {
                let (position, message) = error.parts();
                let location = location(function, position, sources);
                let message = string_literal(&message);
                writeln!(output, "    fail({location}, {message});")
            }
            Terminator::Jump(BlockId(target)) if *target == index + 1 => continue,
            Terminator::Jump(BlockId(target)) => writeln!(output, "    goto bb{target};"),
            Terminator::Branch {
                condition,
                if_true: BlockId(yes),
                if_false: BlockId(no),
            } => {
                writeln!(
                    output,
                    "    if ({}) goto bb{yes}; else goto bb{no};",
                    operand(*condition)
                )
            }
        }
        .unwrap();
    }
    output.push_str("}\n");
}

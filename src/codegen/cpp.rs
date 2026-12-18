mod functions;
mod operands;
mod operations;
mod runtime;
mod types;

use functions::{emit_function, signature};
use operands::{binary, location, operand, sequence_path, string_literal};
use operations::emit_operation;
use types::type_name;
mod compact;

use crate::types::BitCount;
use crate::{lir::*, source::SourceFiles};
use std::fmt::Write;

pub(crate) fn generate(program: &Program, sources: &SourceFiles, compact: bool) -> String {
    let _stage = crate::diagnostics::enter(crate::diagnostics::Stage::Cpp);
    let mut output = String::new();
    types::emit_records(&mut output, program);
    for (index, function) in program.functions.iter().enumerate() {
        signature(&mut output, &format!("fn{index}"), function);
        output.push_str(";\n");
    }
    for (index, function) in program.functions.iter().enumerate() {
        emit_function(
            &mut output,
            &format!("fn{index}"),
            function,
            sources,
            &program.functions,
        );
    }
    emit_function(
        &mut output,
        "run",
        &program.entry,
        sources,
        &program.functions,
    );
    output.push_str(
        "\n} // namespace rusk_detail\n\nint main() {\n    try {\n        rusk_detail::run();\n    } catch (const rusk_detail::runtime_failure&) {\n        return 1;\n    } catch (const std::bad_alloc&) {\n        return 1;\n    } catch (const std::length_error&) {\n        return 1;\n    }\n    return 0;\n}\n",
    );
    let mut submission = crate::metadata::cpp_header(sources, compact);
    runtime::append_program(&mut submission, &output, compact);
    submission
}

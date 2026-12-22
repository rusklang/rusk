mod binary;
mod call;
mod compact;
mod functions;
mod operations;
mod records;
mod runtime;
mod runtime_error;
mod storage;
mod types;
mod vector;

use super::layout::InlineRecords;
use crate::types::BitCount;
use functions::emit_function;
use types::{llvm_type, record_width, sequence_layout, sequence_width};

use crate::lir::{
    BinaryOp, BlockId, CallArgument, CharOperand, CheckedOp, Function, FunctionId, LocalId,
    Operand, Operation, PathStep, Program, SequencePath, Terminator, Type,
};
use crate::source::SourceFiles;
use runtime_error::RuntimeErrors;
use std::fmt::{Display, Write};

pub(crate) fn generate(
    program: &Program,
    sources: &SourceFiles,
    compact: bool,
) -> Result<String, String> {
    let _stage = crate::diagnostics::enter(crate::diagnostics::Stage::Llvm);
    let mut ir = crate::metadata::llvm_header(sources, compact);
    let start = ir.len();
    ir.push_str(concat!(
        "declare i32 @putchar(i32)\n",
        "declare i32 @fflush(ptr)\n",
        "declare void @exit(i32) noreturn\n",
        "declare double @llvm.pow.f64(double, double)\n",
        "declare i64 @llvm.ctpop.i64(i64)\n",
        "declare i64 @llvm.cttz.i64(i64, i1 immarg)\n",
        "declare i64 @llvm.ctlz.i64(i64, i1 immarg)\n",
        "declare { i64, i1 } @llvm.sadd.with.overflow.i64(i64, i64)\n",
        "declare { i64, i1 } @llvm.ssub.with.overflow.i64(i64, i64)\n",
        "declare { i64, i1 } @llvm.smul.with.overflow.i64(i64, i64)\n",
        "declare { i128, i1 } @llvm.sadd.with.overflow.i128(i128, i128)\n",
        "declare { i128, i1 } @llvm.ssub.with.overflow.i128(i128, i128)\n",
        "declare { i128, i1 } @llvm.smul.with.overflow.i128(i128, i128)\n\n",
    ));
    runtime_error::emit_location_type(&mut ir);
    let inline = InlineRecords::new(program);
    records::emit(&mut ir, program, &inline);
    let mut errors = RuntimeErrors::new(sources);
    let fallible = runtime_error::fallible_functions(&program.functions);
    emit_function(
        &mut ir,
        &inline,
        &program.entry,
        &program.functions,
        None,
        &fallible,
        &mut errors,
    );
    for (index, function) in program.functions.iter().enumerate() {
        ir.push('\n');
        emit_function(
            &mut ir,
            &inline,
            function,
            &program.functions,
            Some(index),
            &fallible,
            &mut errors,
        );
    }
    errors.emit_runtime(&mut ir);
    runtime::emit(&mut ir, program);
    if compact {
        let body = compact::shorten(&ir[start..])?;
        ir.truncate(start);
        ir.push_str(&body);
    }
    Ok(ir)
}

struct FunctionEmitter<'a, 'source> {
    ir: &'a mut String,
    inline: &'a InlineRecords,
    locals: &'a [Type],
    function: &'a Function,
    functions: &'a [Function],
    next_temp: usize,
    fallible: &'a [bool],
    needs_cleanup: bool,
    errors: &'a mut RuntimeErrors<'source>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lir::BasicBlock;

    #[test]
    fn copies_the_reassigned_integer_local() {
        let local = LocalId(0);
        let program = Program {
            entry: Function {
                track_caller: false,
                locals: vec![Type::Int, Type::Int],
                ref_parameters: vec![],
                borrowed_parameters: vec![],
                return_type: None,
                blocks: vec![BasicBlock {
                    operations: vec![
                        Operation::Assign {
                            destination: local,
                            value: Operand::Int(12),
                        },
                        Operation::Assign {
                            destination: local,
                            value: Operand::Int(34),
                        },
                        Operation::Assign {
                            destination: LocalId(1),
                            value: Operand::Local(local),
                        },
                    ],
                    terminator: Terminator::Return(None),
                }],
            },
            functions: vec![],
            records: Default::default(),
        };

        let ir = generate(&program, &SourceFiles::default(), false).unwrap();
        assert!(ir.contains(concat!(
            "bb0:\n",
            "  store i64 12, ptr %slot0\n",
            "  store i64 34, ptr %slot0\n",
            "  %v0 = load i64, ptr %slot0\n",
            "  store i64 %v0, ptr %slot1\n",
            "  ret i32 0\n",
        )));
    }
}

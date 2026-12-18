use super::*;

pub(super) fn emit_function(
    ir: &mut String,
    inline: &InlineRecords,
    function: &Function,
    functions: &[Function],
    id: Option<usize>,
    fallible: &[bool],
    errors: &mut RuntimeErrors<'_>,
) {
    if let Some(id) = id {
        let result = function
            .return_type
            .map_or_else(|| "void".into(), |ty| llvm_type(inline, ty));
        write!(ir, "define internal {result} @rusk.fn.{id}(").unwrap();
    } else {
        assert!(function.parameter_types().is_empty() && function.return_type.is_none());
        ir.push_str("define i32 @main(");
    }
    for (index, &ty) in function.parameter_types().iter().enumerate() {
        if index != 0 {
            ir.push_str(", ");
        }
        if function.is_ref_parameter(index) {
            write!(ir, "ptr %slot{index}").unwrap();
        } else {
            write!(ir, "{} %arg{index}", llvm_type(inline, ty)).unwrap();
        }
    }
    if function.track_caller {
        if !function.parameter_types().is_empty() {
            ir.push_str(", ");
        }
        ir.push_str("%rusk.loc %caller");
    }
    ir.push_str(") {\nentry:\n");
    for (index, &ty) in function.locals.iter().enumerate() {
        if function.is_ref_parameter(index) {
            continue;
        }
        writeln!(ir, "  %slot{index} = alloca {}", llvm_type(inline, ty)).unwrap();
        if inline.owns_heap(ty) {
            writeln!(ir, "  store ptr null, ptr %slot{index}").unwrap();
        }
    }
    for (index, &ty) in function.parameter_types().iter().enumerate() {
        if !function.is_ref_parameter(index) {
            writeln!(
                ir,
                "  store {} %arg{index}, ptr %slot{index}",
                llvm_type(inline, ty)
            )
            .unwrap();
        }
    }
    ir.push_str("  br label %bb0\n");

    let mut emitter = FunctionEmitter {
        inline,
        ir,
        locals: &function.locals,
        function,
        functions,
        next_temp: 0,
        fallible,
        needs_cleanup: false,
        errors,
    };
    for (index, block) in function.blocks.iter().enumerate() {
        writeln!(emitter.ir, "bb{index}:").unwrap();
        for operation in &block.operations {
            emitter.operation(operation);
        }
        emitter.terminator(&block.terminator, id.is_none());
    }
    if emitter.needs_cleanup {
        emitter.ir.push_str("failure.cleanup:\n");
        emitter.release_sequences();
        match (id, function.return_type) {
            (None, _) => emitter.ir.push_str("  ret i32 1\n"),
            (_, None) => emitter.ir.push_str("  ret void\n"),
            (_, Some(ty)) => writeln!(
                emitter.ir,
                "  ret {} zeroinitializer",
                llvm_type(inline, ty)
            )
            .unwrap(),
        }
    }
    emitter.ir.push_str("}\n");
}

impl FunctionEmitter<'_, '_> {
    pub(super) fn terminator(&mut self, terminator: &Terminator, is_entry: bool) {
        match *terminator {
            Terminator::Unreachable => self.ir.push_str("  unreachable\n"),
            Terminator::Return(None) if is_entry => {
                self.release_sequences();
                self.ir.push_str("  ret i32 0\n");
            }
            Terminator::Return(None) => {
                assert!(self.function.return_type.is_none());
                self.release_sequences();
                self.ir.push_str("  ret void\n");
            }
            Terminator::Return(Some(value)) => {
                let ty = self
                    .function
                    .return_type
                    .expect("LIR return value requires a result type");
                let mut result = self.operand(value, ty);
                if self.inline.owns_heap(ty) {
                    let Operand::Local(LocalId(slot)) = value else {
                        unreachable!("a sequence result requires a local");
                    };
                    if self.function.is_ref_parameter(slot) {
                        result = self.clone_sequence(&result, ty);
                    } else {
                        writeln!(self.ir, "  store ptr null, ptr %slot{slot}").unwrap();
                    }
                }
                self.release_sequences();
                writeln!(self.ir, "  ret {} {result}", llvm_type(self.inline, ty)).unwrap();
            }
            Terminator::Fail(ref error) => {
                self.needs_cleanup = true;
                self.errors.emit_failure(self.ir, self.function, error);
            }
            Terminator::Jump(BlockId(target)) => {
                writeln!(self.ir, "  br label %bb{target}").unwrap();
            }
            Terminator::Branch {
                condition,
                if_true: BlockId(if_true),
                if_false: BlockId(if_false),
            } => {
                let condition = self.operand(condition, Type::Bool);
                writeln!(
                    self.ir,
                    "  br i1 {condition}, label %bb{if_true}, label %bb{if_false}"
                )
                .unwrap();
            }
        }
    }
}

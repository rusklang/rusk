use super::*;

impl FunctionLowering<'_> {
    pub(super) fn write(&mut self, value: Operand) {
        match value {
            Operand::Float(_) => unreachable!("custom writer resolved in HIR"),
            Operand::Int128(value) => self.write_text(&value.to_string()),
            Operand::Int(value) => self.write_text(&value.to_string()),
            Operand::Char(value) => self
                .operations
                .push(Operation::Write(CharOperand::Constant(value))),
            Operand::Bool(value) => self.write_text(if value { "Yes" } else { "No" }),
            Operand::Local(local) => match self.locals[local.0] {
                Type::Int => self.write_integer(value),
                Type::Char => self
                    .operations
                    .push(Operation::Write(CharOperand::Local(local))),
                Type::Bool => self.write_bool(value),
                Type::Float | Type::Int128 | Type::Record(_) => {
                    unreachable!("custom writer resolved in HIR")
                }
                Type::Vector { .. } => self.write_vector(value),
                Type::Str => self.write_string(value),
            },
        }
    }

    fn write_integer(&mut self, value: Operand) {
        self.needs_integer_output = true;
        self.operations.push(Operation::Call {
            destination: None,
            function: self.integer_output,
            position: None,
            arguments: vec![CallArgument::Value(value)],
        });
    }

    pub(super) fn write_text(&mut self, text: &str) {
        self.operations.extend(
            text.bytes()
                .map(|byte| Operation::Write(CharOperand::Constant(byte))),
        );
    }

    fn write_bool(&mut self, value: Operand) {
        let yes = self.new_block();
        let no = self.new_block();
        let done = self.new_block();
        self.branch(value, yes, no);
        for (target, text) in [(yes, "Yes"), (no, "No")] {
            self.start_block(target);
            self.write_text(text);
            self.end_block(Terminator::Jump(done));
        }
        self.start_block(done);
    }
}

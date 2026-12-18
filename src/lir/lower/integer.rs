use super::*;

impl FunctionLowering<'_> {
    pub(super) fn update_integer(
        &mut self,
        op: hir::IntegerOp,
        left: Operand,
        right: Operand,
        position: crate::source::Position,
        store: impl FnOnce(&mut Self, Operand),
    ) {
        let comparison = match op {
            hir::IntegerOp::Minimum => hir::ComparisonOp::Less,
            hir::IntegerOp::Maximum => hir::ComparisonOp::Greater,
            _ => {
                let value = self.integer_operation(op, left, right, position);
                store(self, value);
                return;
            }
        };
        let improves = self.compare(comparison, right, left);
        let update = self.new_block();
        let done = self.new_block();
        self.branch(improves, update, done);
        self.start_block(update);
        store(self, right);
        self.end_block(Terminator::Jump(done));
        self.start_block(done);
    }

    pub(super) fn integer_operation(
        &mut self,
        op: hir::IntegerOp,
        left: Operand,
        right: Operand,
        position: crate::source::Position,
    ) -> Operand {
        match op {
            hir::IntegerOp::Add
            | hir::IntegerOp::Subtract
            | hir::IntegerOp::Multiply
            | hir::IntegerOp::Divide
            | hir::IntegerOp::Power
                if left.ty(&self.locals) == Type::Float =>
            {
                let op = match op {
                    hir::IntegerOp::Add => BinaryOp::FloatAdd,
                    hir::IntegerOp::Subtract => BinaryOp::FloatSub,
                    hir::IntegerOp::Multiply => BinaryOp::FloatMul,
                    hir::IntegerOp::Power => BinaryOp::FloatPower,
                    _ => BinaryOp::FloatDiv,
                };
                self.binary(op, left, right, Type::Float)
            }
            hir::IntegerOp::Add if left.ty(&self.locals).sequence_element().is_some() => {
                self.concatenate(left, right, position)
            }
            hir::IntegerOp::Add | hir::IntegerOp::Subtract
                if left.ty(&self.locals) == Type::Char =>
            {
                let code = self.extend_to_int(left);
                if right.ty(&self.locals) == Type::Char {
                    let other = self.extend_to_int(right);
                    return self.binary(BinaryOp::Sub, code, other, Type::Int);
                }
                let op = if matches!(op, hir::IntegerOp::Add) {
                    BinaryOp::Add
                } else {
                    BinaryOp::Sub
                };
                // An overflowing i64 offset from ASCII wraps outside 0..128.
                let shifted = self.binary(op, code, right, Type::Int);
                self.checked_char(shifted, position)
            }
            hir::IntegerOp::Add => self.checked(CheckedOp::Add, left, right, position),
            hir::IntegerOp::Subtract => self.checked(CheckedOp::Subtract, left, right, position),
            hir::IntegerOp::Multiply => self.checked(CheckedOp::Multiply, left, right, position),
            hir::IntegerOp::Divide => self.divide(DivisionResult::Quotient, left, right, position),
            hir::IntegerOp::Remainder => {
                self.divide(DivisionResult::Remainder, left, right, position)
            }
            hir::IntegerOp::BitAnd => {
                self.binary(BinaryOp::BitAnd, left, right, left.ty(&self.locals))
            }
            hir::IntegerOp::BitOr => {
                self.binary(BinaryOp::BitOr, left, right, left.ty(&self.locals))
            }
            hir::IntegerOp::BitXor => {
                self.binary(BinaryOp::BitXor, left, right, left.ty(&self.locals))
            }
            hir::IntegerOp::ShiftLeft => self.shift(ShiftDirection::Left, left, right),
            hir::IntegerOp::ShiftRight => self.shift(ShiftDirection::Right, left, right),
            hir::IntegerOp::Power => self.power(left, right, position),
            hir::IntegerOp::Minimum | hir::IntegerOp::Maximum => {
                let comparison = if matches!(op, hir::IntegerOp::Minimum) {
                    hir::ComparisonOp::Less
                } else {
                    hir::ComparisonOp::Greater
                };
                let improves = self.compare(comparison, right, left);
                self.select_value(improves, right, left)
            }
        }
    }

    pub(super) fn binary(
        &mut self,
        op: BinaryOp,
        left: Operand,
        right: Operand,
        result_type: Type,
    ) -> Operand {
        let destination = self.local(result_type);
        self.operations.push(Operation::Binary {
            destination,
            op,
            left,
            right,
        });
        Operand::Local(destination)
    }
}

use super::*;

impl FunctionEmitter<'_, '_> {
    pub(super) fn binary(
        &mut self,
        destination: LocalId,
        op: BinaryOp,
        left: Operand,
        right: Operand,
    ) {
        let ty = left.ty(self.locals);
        if ty.record_leaf().is_some() && matches!(op, BinaryOp::Equal | BinaryOp::NotEqual) {
            let a = self.operand(left, ty);
            let b = self.operand(right, ty);
            let mut eq = self.temporary(records::equal(self.inline, ty, &a, &b));
            if matches!(op, BinaryOp::NotEqual) {
                eq = self.temporary(format_args!("xor i1 {eq}, true"));
            }
            self.store(destination, Type::Bool, &eq);
            return;
        }
        let (instruction, input_type, output_type) = match op {
            BinaryOp::FloatPower => {
                let base = self.operand(left, ty);
                let exponent = self.operand(right, ty);
                let result = self.temporary(format_args!(
                    "call double @llvm.pow.f64(double {base}, double {exponent})"
                ));
                self.store(destination, ty, &result);
                return;
            }
            BinaryOp::FloatAdd => ("fadd", ty, ty),
            BinaryOp::FloatSub => ("fsub", ty, ty),
            BinaryOp::FloatMul => ("fmul", ty, ty),
            BinaryOp::FloatDiv => ("fdiv", ty, ty),
            BinaryOp::Equal if ty == Type::Float => ("fcmp oeq", ty, Type::Bool),
            BinaryOp::NotEqual if ty == Type::Float => ("fcmp une", ty, Type::Bool),
            BinaryOp::LessThan if ty == Type::Float => ("fcmp olt", ty, Type::Bool),
            BinaryOp::LessEqual if ty == Type::Float => ("fcmp ole", ty, Type::Bool),
            BinaryOp::GreaterThan if ty == Type::Float => ("fcmp ogt", ty, Type::Bool),
            BinaryOp::GreaterEqual if ty == Type::Float => ("fcmp oge", ty, Type::Bool),
            BinaryOp::Add => ("add", ty, ty),
            BinaryOp::Sub => ("sub", ty, ty),
            BinaryOp::UnsignedDiv => ("udiv", ty, ty),
            BinaryOp::UnsignedRem => ("urem", ty, ty),
            BinaryOp::SignedDiv => ("sdiv", ty, ty),
            BinaryOp::SignedRem => ("srem", ty, ty),
            BinaryOp::LessThan if matches!(ty, Type::Int | Type::Int128) => {
                ("icmp slt", ty, Type::Bool)
            }
            BinaryOp::LessThan => ("icmp ult", ty, Type::Bool),
            BinaryOp::LessEqual if matches!(ty, Type::Int | Type::Int128) => {
                ("icmp sle", ty, Type::Bool)
            }
            BinaryOp::LessEqual => ("icmp ule", ty, Type::Bool),
            BinaryOp::GreaterThan if matches!(ty, Type::Int | Type::Int128) => {
                ("icmp sgt", ty, Type::Bool)
            }
            BinaryOp::GreaterThan => ("icmp ugt", ty, Type::Bool),
            BinaryOp::GreaterEqual if matches!(ty, Type::Int | Type::Int128) => {
                ("icmp sge", ty, Type::Bool)
            }
            BinaryOp::GreaterEqual => ("icmp uge", ty, Type::Bool),
            BinaryOp::UnsignedGreaterEqual => ("icmp uge", ty, Type::Bool),
            BinaryOp::Equal => ("icmp eq", ty, Type::Bool),
            BinaryOp::NotEqual => ("icmp ne", ty, Type::Bool),
            BinaryOp::BitAnd => ("and", ty, ty),
            BinaryOp::BitOr => ("or", ty, ty),
            BinaryOp::ShiftLeft => ("shl", ty, ty),
            BinaryOp::ArithmeticShiftRight => ("ashr", ty, ty),
            BinaryOp::BitXor => ("xor", ty, ty),
            BinaryOp::BoolOr => ("or", Type::Bool, Type::Bool),
            BinaryOp::BoolAnd => ("and", Type::Bool, Type::Bool),
        };
        let left = self.operand(left, input_type);
        let right = self.operand(right, input_type);
        let input_type = llvm_type(self.inline, input_type);
        let result = self.temporary(format_args!("{instruction} {input_type} {left}, {right}"));
        self.store(destination, output_type, &result);
    }
}

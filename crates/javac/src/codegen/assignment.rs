use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_assignment(
        &mut self,
        op: AssignOp,
        lhs: &Expr,
        rhs: &Expr,
        void_context: bool,
    ) -> JType {
        match lhs {
            Expr::Name(name, _) => self.emit_name_assignment(op, lhs, name, rhs, void_context),
            Expr::ArrayAccess { array, index, .. } => {
                self.emit_array_assignment(op, array, index, rhs, void_context)
            }
            Expr::Field {
                receiver,
                name,
                site_id,
                ..
            } => self.emit_field_assign_expr(op, lhs, receiver, name, site_id, rhs, void_context),
            _ => JType::Int,
        }
    }
}

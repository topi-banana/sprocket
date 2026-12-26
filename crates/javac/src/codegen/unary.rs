use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_unary(&mut self, op: UnaryOp, expr: &Expr) -> JType {
        match op {
            UnaryOp::Plus => {
                let ty = self.expr_type(expr);
                self.emit_expr(expr);
                if ty.is_reference() && unboxed_type(&ty).is_some() {
                    let prim = unboxed_type(&ty).unwrap();
                    self.convert_stack_line(&ty, &prim, Some(expr.line()));
                    if prim.is_int_like() { JType::Int } else { prim }
                } else if ty.is_int_like() {
                    JType::Int
                } else {
                    ty
                }
            }
            UnaryOp::Minus => {
                if let Expr::IntLit(value, _) = expr {
                    self.emit_int(value.wrapping_neg());
                    return JType::Int;
                }
                if let Expr::LongLit(value, _) = expr {
                    self.emit_long(value.wrapping_neg());
                    return JType::Long;
                }
                if let Expr::FloatLit(bits, _) = expr {
                    self.emit_float(bits ^ 0x8000_0000);
                    return JType::Float;
                }
                if let Expr::DoubleLit(bits, _) = expr {
                    self.emit_double(bits ^ 0x8000_0000_0000_0000);
                    return JType::Double;
                }
                let mut ty = self.expr_type(expr);
                self.emit_expr(expr);
                if ty.is_reference() && unboxed_type(&ty).is_some() {
                    let prim = unboxed_type(&ty).unwrap();
                    self.convert_stack_line(&ty, &prim, Some(expr.line()));
                    ty = prim;
                }
                let promoted = if ty.is_int_like() {
                    JType::Int
                } else {
                    ty.clone()
                };
                if promoted == JType::Int && ty != JType::Int {
                    self.convert_stack(&ty, &JType::Int);
                }
                self.pop_stack();
                let opcode = match promoted {
                    JType::Int => 0x74,
                    JType::Long => 0x75,
                    JType::Float => 0x76,
                    JType::Double => 0x77,
                    _ => 0x74,
                };
                self.emit_op(opcode);
                self.push_stack(VType::from_jtype(&promoted));
                promoted
            }
            UnaryOp::Not => {
                let false_label = self.new_label();
                let end_label = self.new_label();
                self.emit_cond_false(
                    &Expr::Unary {
                        op: UnaryOp::Not,
                        expr: Box::new(expr.clone()),
                        line: expr.line(),
                    },
                    false_label,
                );
                self.emit_op(0x04);
                self.push_stack(VType::Int);
                self.emit_goto(end_label);
                self.place_label(false_label);
                self.emit_op(0x03);
                self.push_stack(VType::Int);
                self.place_label(end_label);
                JType::Boolean
            }
            UnaryOp::BitNot => {
                let mut ty = self.expr_type(expr);
                self.emit_expr(expr);
                if ty.is_reference() && unboxed_type(&ty).is_some() {
                    let prim = unboxed_type(&ty).unwrap();
                    self.convert_stack_line(&ty, &prim, Some(expr.line()));
                    ty = prim;
                }
                let promoted = if ty.is_int_like() {
                    JType::Int
                } else {
                    ty.clone()
                };
                if promoted == JType::Int && ty != JType::Int {
                    self.convert_stack(&ty, &JType::Int);
                }
                if promoted == JType::Long {
                    self.emit_long(-1);
                    self.pop_stack();
                    self.emit_op(0x83); // lxor
                    self.pop_stack();
                    self.push_stack(VType::Long);
                } else {
                    self.emit_int(-1);
                    self.pop_stack();
                    self.pop_stack();
                    self.emit_op(0x82); // ixor
                    self.push_stack(VType::Int);
                }
                promoted
            }
            UnaryOp::PreInc | UnaryOp::PreDec | UnaryOp::PostInc | UnaryOp::PostDec => {
                self.emit_inc_dec(op, expr, false)
            }
        }
    }
}

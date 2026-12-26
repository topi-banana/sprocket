use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_assert_stmt(&mut self, cond: &Expr, message: &Option<Expr>, line: &u32) {
        let const_cond = self.eval_const_int(cond);
        if matches!(const_cond, Some(value) if value != 0) {
            return;
        }
        self.set_line(*line);
        let end = self.new_label();
        let assert_owner = self
            .class
            .assertions_disabled_owner
            .clone()
            .unwrap_or_else(|| self.class.internal_name.clone());
        let field = self
            .pool
            .fieldref(&assert_owner, "$assertionsDisabled", "Z");
        self.emit_u2(0xb2, field);
        self.push_stack(VType::Int);
        self.pop_stack();
        self.emit_branch(0x9a, end);
        if !matches!(const_cond, Some(0)) {
            self.set_line(*line);
            self.emit_cond_true(cond, end);
        }
        let error_class = self.pool.class("java/lang/AssertionError");
        self.emit_u2(0xbb, error_class);
        self.push_stack(VType::Object("java/lang/AssertionError".into()));
        self.emit_op(0x59);
        if let Some(top) = self.stack.last() {
            self.push_stack(top.clone());
        }
        if let Some(message) = message {
            let message_ty = self.expr_type(message);
            let (target_ty, descriptor) = match &message_ty {
                JType::Boolean => (JType::Boolean, "(Z)V"),
                JType::Char => (JType::Char, "(C)V"),
                JType::Byte | JType::Short | JType::Int => (JType::Int, "(I)V"),
                JType::Long => (JType::Long, "(J)V"),
                JType::Float => (JType::Float, "(F)V"),
                JType::Double => (JType::Double, "(D)V"),
                _ => (
                    JType::Object("java/lang/Object".into()),
                    "(Ljava/lang/Object;)V",
                ),
            };
            self.emit_expr_as(message, &target_ty);
            let ctor = self
                .pool
                .methodref("java/lang/AssertionError", "<init>", descriptor);
            self.pop_stack();
            self.pop_stack();
            self.emit_u2(0xb7, ctor);
        } else {
            let ctor = self
                .pool
                .methodref("java/lang/AssertionError", "<init>", "()V");
            self.pop_stack();
            self.emit_u2(0xb7, ctor);
        }
        if let Some(top) = self.stack.last_mut() {
            *top = VType::Object("java/lang/AssertionError".into());
        }
        self.pop_stack();
        self.emit_op(0xbf);
        self.reachable = false;
        self.place_label(end);
    }
}

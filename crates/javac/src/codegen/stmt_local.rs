use super::*;
use sprocket_semantic::model::LocalDeclaration;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_local_var_stmt(
        &mut self,
        ty: &JType,
        gtype_sig: &Option<String>,
        declarations: &[LocalDeclaration],
        line: &u32,
        flags: &u16,
    ) {
        let base_gtype = if is_var_type(ty) {
            None
        } else {
            Some(
                gtype_sig
                    .as_deref()
                    .map(parse_type_signature)
                    .unwrap_or_else(|| GType::from_jtype(ty)),
            )
        };
        for declaration in declarations {
            let mut declaration_ty = ty.clone();
            for _ in 0..declaration.dims {
                declaration_ty = JType::Array(Box::new(declaration_ty));
            }
            let mut declaration_gtype = base_gtype
                .clone()
                .map(|mut gty| {
                    for _ in 0..declaration.dims {
                        gty = GType::Array(Box::new(gty));
                    }
                    gty
                })
                .unwrap_or_else(|| GType::from_jtype(&declaration_ty));
            if let Some(init) = &declaration.init {
                let init_ty = self.expr_type(init);
                let declared_ty = if is_var_type(ty) {
                    init_ty.clone()
                } else {
                    declaration_ty.clone()
                };
                if is_var_type(ty) {
                    declaration_gtype = self.expr_gtype(init);
                }
                let const_value = if *flags & 0x0010 != 0 {
                    self.eval_const(init)
                        .and_then(|value| coerce_const(value, &init_ty, &declared_ty))
                } else {
                    None
                };
                if const_value.is_some() {
                    let start = self.code.len() as u32;
                    self.declare_local(&declaration.name, declared_ty, 0, start);
                    if let Some(local) = self.locals.last_mut() {
                        local.const_value = const_value;
                        local.is_constant = true;
                        local.gty = declaration_gtype;
                    }
                    continue;
                }
                self.set_line(declaration.line.max(*line));
                let slot = self.allocate_slot(declared_ty.slots());
                self.declare_local(&declaration.name, declared_ty.clone(), slot, u32::MAX);
                let local_index = self.locals.len() - 1;
                {
                    let expected = if !is_var_type(ty) && matches!(init, Expr::Call { .. }) {
                        Some(declaration_gtype.clone())
                    } else {
                        None
                    };
                    let saved_expected = self.expected_gtype.clone();
                    if let Some(expected) = expected {
                        self.expected_gtype = Some(expected);
                    }
                    self.emit_expr_as(init, &declared_ty);
                    self.expected_gtype = saved_expected;
                }
                self.emit_store(&declared_ty, slot);
                let start = self.code.len() as u32;
                self.locals[local_index].start = start;
                self.locals[local_index].gty = declaration_gtype;
            } else {
                let slot = self.allocate_slot(declaration_ty.slots());
                self.declare_local(&declaration.name, declaration_ty, slot, u32::MAX);
                if let Some(local) = self.locals.last_mut() {
                    local.gty = declaration_gtype;
                }
            }
        }
    }

    pub(crate) fn declare_unreachable_local(
        &mut self,
        ty: &JType,
        declarations: &[LocalDeclaration],
        flags: &u16,
    ) {
        let base_gtype = if is_var_type(ty) {
            None
        } else {
            Some(GType::from_jtype(ty))
        };
        for declaration in declarations {
            let mut declaration_ty = ty.clone();
            for _ in 0..declaration.dims {
                declaration_ty = JType::Array(Box::new(declaration_ty));
            }
            let mut declaration_gtype = base_gtype.clone().map(|mut gty| {
                for _ in 0..declaration.dims {
                    gty = GType::Array(Box::new(gty));
                }
                gty
            });
            if let Some(init) = &declaration.init {
                let init_ty = self.expr_type(init);
                let declared_ty = if is_var_type(ty) {
                    init_ty.clone()
                } else {
                    declaration_ty.clone()
                };
                if is_var_type(ty) {
                    declaration_gtype = Some(self.expr_gtype(init));
                }
                let const_value = if *flags & 0x0010 != 0 {
                    self.eval_const(init)
                        .and_then(|value| coerce_const(value, &init_ty, &declared_ty))
                } else {
                    None
                };
                if const_value.is_some() {
                    let start = self.code.len() as u32;
                    self.declare_local(&declaration.name, declared_ty.clone(), 0, start);
                    if let Some(local) = self.locals.last_mut() {
                        local.const_value = const_value;
                        local.is_constant = true;
                        local.gty =
                            declaration_gtype.unwrap_or_else(|| GType::from_jtype(&declared_ty));
                    }
                    continue;
                }
                let slot = self.allocate_slot(declared_ty.slots());
                let start = self.code.len() as u32;
                self.declare_local(&declaration.name, declared_ty.clone(), slot, start);
                if let Some(local) = self.locals.last_mut() {
                    local.gty =
                        declaration_gtype.unwrap_or_else(|| GType::from_jtype(&declared_ty));
                }
            } else {
                let slot = self.allocate_slot(declaration_ty.slots());
                let start = self.code.len() as u32;
                self.declare_local(&declaration.name, declaration_ty.clone(), slot, start);
                if let Some(local) = self.locals.last_mut() {
                    local.gty =
                        declaration_gtype.unwrap_or_else(|| GType::from_jtype(&declaration_ty));
                }
            }
        }
    }
}

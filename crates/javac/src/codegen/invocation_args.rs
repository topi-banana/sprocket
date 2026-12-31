use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_arguments(&mut self, args: &[Expr], params: Option<&[JType]>) {
        for (index, arg) in args.iter().enumerate() {
            if let Some(param) = params.and_then(|params| params.get(index)) {
                self.emit_expr_as(arg, param);
            } else {
                let ty = self.emit_expr(arg);
                if ty.is_wide() {
                    // stack already tracks wide slots
                }
            }
        }
    }
    pub(crate) fn should_pack_varargs(
        &self,
        info: Option<&MethodInfo>,
        args: &[Expr],
        params: &[JType],
    ) -> bool {
        let Some(info) = info else {
            return false;
        };
        info.flags & sprocket_semantic::model::ACC_VARARGS != 0
            && !params.is_empty()
            && (args.len() != params.len()
                || !args.last().is_some_and(|last| {
                    self.program
                        .is_assignable(&self.expr_type(last), params.last().unwrap())
                }))
    }
    pub(crate) fn emit_invocation_args(
        &mut self,
        args: &[Expr],
        params: Option<&[JType]>,
        pack_varargs: bool,
        varargs_generic: bool,
        explicit_type_args: &[JType],
        element_override: Option<JType>,
    ) {
        if !pack_varargs {
            self.emit_arguments(args, params);
            return;
        }
        let params = params.unwrap_or(&[]);
        let fixed = params.len().saturating_sub(1);
        let fixed_count = fixed.min(args.len());
        let fixed_params: Vec<JType> = params[..fixed].to_vec();
        self.emit_arguments(&args[..fixed_count], Some(&fixed_params[..fixed_count]));
        let mut element = match params.last() {
            Some(JType::Array(element)) => (**element).clone(),
            _ => JType::Object("java/lang/Object".into()),
        };
        let extra = &args[fixed_count..];
        let mut inferred_override = element_override;
        if matches!(&element, JType::Object(name) if name == "java/lang/Object")
            && explicit_type_args.len() == 1
            && explicit_type_args[0].is_reference()
        {
            element = explicit_type_args[0].clone();
            inferred_override = None;
        }
        if let Some(override_element) = inferred_override {
            element = override_element;
        } else if varargs_generic
            && matches!(&element, JType::Object(name) if name == "java/lang/Object")
            && !extra.is_empty()
        {
            let mut boxed: Vec<JType> = Vec::new();
            let mut all_reference = true;
            for arg in extra {
                let ty = self.expr_type(arg);
                if matches!(ty, JType::Null) {
                    continue;
                }
                let ty = box_if_primitive(&ty);
                if !ty.is_reference() {
                    all_reference = false;
                    break;
                }
                boxed.push(ty);
            }
            if all_reference && !boxed.is_empty() {
                let common = self.common_supertype_of(&boxed);
                let use_common = match &common {
                    JType::Object(name) => name != "java/lang/Object",
                    JType::Array(_) => true,
                    _ => false,
                };
                if use_common {
                    element = common;
                }
            }
        }
        self.emit_int(extra.len() as i32);
        self.emit_new_array(&element);
        let array_ty = JType::Array(Box::new(element.clone()));
        let array_vtype = VType::from_jtype(&array_ty);
        for (index, arg) in extra.iter().enumerate() {
            self.emit_op(0x59);
            self.push_stack(array_vtype.clone());
            self.emit_int(index as i32);
            self.emit_expr_as(arg, &element);
            self.pop_stack();
            self.pop_stack();
            self.pop_stack();
            self.emit_op(array_store_opcode(&element));
        }
    }
}

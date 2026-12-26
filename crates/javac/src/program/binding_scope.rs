use super::*;

pub(crate) fn method_source_descriptor(method: &MethodDecl) -> String {
    let mut desc = String::from("(");
    for param in &method.params {
        if param.synthetic {
            continue;
        }
        desc.push_str(&param.ty.descriptor());
    }
    desc.push(')');
    desc.push_str(&method.return_ty.descriptor());
    desc
}

pub(crate) fn method_matches_enclosing(method: &MethodDecl, desc: &str) -> bool {
    method.descriptor == desc || method_source_descriptor(method) == desc
}

pub(crate) fn method_key(method: &MethodDecl) -> String {
    alloc::format!(
        "{}@{}:{}",
        method.name,
        method.line,
        method_source_descriptor(method)
    )
}

pub(crate) fn collect_local_binding_infos_block(
    block: &Block,
    out: &mut Vec<(String, JType, bool)>,
) {
    for statement in &block.statements {
        collect_local_binding_infos_stmt(statement, out);
    }
}

pub(crate) fn collect_local_binding_infos_stmt(
    statement: &Stmt,
    out: &mut Vec<(String, JType, bool)>,
) {
    match statement {
        Stmt::Block(block) => collect_local_binding_infos_block(block, out),
        Stmt::LocalVar {
            ty,
            declarations,
            flags,
            ..
        } => {
            for declaration in declarations {
                let mut declared_ty = ty.clone();
                for _ in 0..declaration.dims {
                    declared_ty = JType::Array(alloc::boxed::Box::new(declared_ty));
                }
                if matches!(&declared_ty, JType::Object(name) if name == "var")
                    && let Some(init) = &declaration.init
                {
                    declared_ty = simple_local_type(init);
                }
                let is_const =
                    flags & ACC_FINAL != 0 && declaration.init.as_ref().is_some_and(is_const_expr);
                out.push((declaration.name.clone(), declared_ty, is_const));
            }
        }
        Stmt::If {
            then_branch,
            else_branch,
            ..
        } => {
            collect_local_binding_infos_stmt(then_branch, out);
            if let Some(else_branch) = else_branch {
                collect_local_binding_infos_stmt(else_branch, out);
            }
        }
        Stmt::While { body, .. } | Stmt::DoWhile { body, .. } => {
            collect_local_binding_infos_stmt(body, out);
        }
        Stmt::For { init, body, .. } => {
            for stmt in init {
                collect_local_binding_infos_stmt(stmt, out);
            }
            collect_local_binding_infos_stmt(body, out);
        }
        Stmt::EnhancedFor {
            var_name,
            var_ty,
            body,
            ..
        } => {
            let ty = if matches!(var_ty, JType::Object(name) if name == "var") {
                JType::Object("java/lang/Object".into())
            } else {
                var_ty.clone()
            };
            out.push((var_name.clone(), ty, false));
            collect_local_binding_infos_stmt(body, out);
        }
        Stmt::Try {
            resources,
            body,
            catches,
            finally,
            ..
        } => {
            for resource in resources {
                if let Some(name) = &resource.name {
                    let ty = match resource.ty.clone() {
                        Some(ty) if !matches!(&ty, JType::Object(name) if name == "var") => ty,
                        _ => resource
                            .init
                            .as_ref()
                            .map(simple_local_type)
                            .unwrap_or_else(|| JType::Object("java/lang/Object".into())),
                    };
                    out.push((name.clone(), ty, false));
                }
            }
            collect_local_binding_infos_block(body, out);
            for catch in catches {
                out.push((catch.name.clone(), catch.ty.clone(), false));
                collect_local_binding_infos_block(&catch.body, out);
            }
            if let Some(finally) = finally {
                collect_local_binding_infos_block(finally, out);
            }
        }
        Stmt::Switch { cases, .. } => {
            for case in cases {
                for statement in &case.statements {
                    collect_local_binding_infos_stmt(statement, out);
                }
            }
        }
        _ => {}
    }
}

pub(crate) fn method_scope_bindings(class_internal: &str, method: &MethodDecl) -> Vec<VarBinding> {
    let mut result = Vec::new();
    let key = method_key(method);
    let mut param_index = 0usize;
    for param in &method.params {
        if param.synthetic {
            continue;
        }
        if param.name.is_empty() {
            param_index += 1;
            continue;
        }
        result.push(VarBinding {
            origin: alloc::format!("{class_internal}#{key}#p{param_index}"),
            name: param.name.clone(),
            ty: param.ty.clone(),
            is_const: false,
            inside_root: true,
            rank: 0,
        });
        param_index += 1;
    }
    if let Some(body) = &method.body {
        let mut locals = Vec::new();
        collect_local_binding_infos_block(body, &mut locals);
        for (index, (name, ty, is_const)) in locals.into_iter().enumerate() {
            if name.is_empty() {
                continue;
            }
            result.push(VarBinding {
                origin: alloc::format!("{class_internal}#{key}#l{index}"),
                name,
                ty,
                is_const,
                inside_root: true,
                rank: 0,
            });
        }
    }
    result
}

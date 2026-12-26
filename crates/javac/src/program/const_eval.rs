use super::*;

pub(crate) fn find_enclosing_method<'a>(
    class: &'a ClassDecl,
    name: &str,
    descriptor: &str,
) -> Option<&'a MethodDecl> {
    if let Some(method) = class
        .methods
        .iter()
        .find(|method| method.name == name && method.descriptor == descriptor)
    {
        return Some(method);
    }
    let old_params = descriptor.split(')').next().unwrap_or(descriptor);
    class
        .methods
        .iter()
        .find(|method| method.name == name && method.descriptor.starts_with(old_params))
}

pub(crate) fn const_to_i64_local(value: &ConstValue) -> Option<i64> {
    match value {
        ConstValue::Integer(value) => Some(i64::from(*value)),
        ConstValue::Long(value) => Some(*value),
        _ => None,
    }
}

pub(crate) fn const_to_f64_local(value: &ConstValue) -> Option<f64> {
    match value {
        ConstValue::Integer(value) => Some(f64::from(*value)),
        ConstValue::Long(value) => Some(*value as f64),
        ConstValue::Float(bits) => Some(f32::from_bits(*bits) as f64),
        ConstValue::Double(bits) => Some(f64::from_bits(*bits)),
        _ => None,
    }
}

pub(crate) fn const_display_local(value: &ConstValue, ty: &JType) -> Option<String> {
    match value {
        ConstValue::String(value) => Some(value.clone()),
        ConstValue::Integer(value) => match ty {
            JType::Boolean => Some(if *value == 0 { "false" } else { "true" }.into()),
            JType::Char => Some(char::from_u32(*value as u32)?.to_string()),
            JType::Int | JType::Byte | JType::Short => Some((*value).to_string()),
            _ => Some(value.to_string()),
        },
        ConstValue::Long(value) => Some(value.to_string()),
        ConstValue::Float(bits) => Some(f32::from_bits(*bits).to_string()),
        ConstValue::Double(bits) => Some(f64::from_bits(*bits).to_string()),
    }
}

pub(crate) fn eval_local_const(expr: &Expr) -> Option<ConstValue> {
    match expr {
        Expr::IntLit(value, _) => Some(ConstValue::Integer(*value)),
        Expr::LongLit(value, _) => Some(ConstValue::Long(*value)),
        Expr::FloatLit(bits, _) => Some(ConstValue::Float(*bits)),
        Expr::DoubleLit(bits, _) => Some(ConstValue::Double(*bits)),
        Expr::CharLit(value, _) => Some(ConstValue::Integer(i32::from(*value))),
        Expr::BoolLit(value, _) => Some(ConstValue::Integer(i32::from(*value))),
        Expr::StringLit(value, _) => Some(ConstValue::String(value.clone())),
        Expr::Unary { op, expr, .. } => match op {
            crate::model::UnaryOp::Plus => eval_local_const(expr),
            crate::model::UnaryOp::Minus => match eval_local_const(expr)? {
                ConstValue::Integer(v) => Some(ConstValue::Integer(v.wrapping_neg())),
                ConstValue::Long(v) => Some(ConstValue::Long(v.wrapping_neg())),
                ConstValue::Float(bits) => {
                    Some(ConstValue::Float((-f32::from_bits(bits)).to_bits()))
                }
                ConstValue::Double(bits) => {
                    Some(ConstValue::Double((-f64::from_bits(bits)).to_bits()))
                }
                other => Some(other),
            },
            crate::model::UnaryOp::BitNot => match eval_local_const(expr)? {
                ConstValue::Integer(v) => Some(ConstValue::Integer(!v)),
                ConstValue::Long(v) => Some(ConstValue::Long(!v)),
                _ => None,
            },
            crate::model::UnaryOp::Not => match eval_local_const(expr)? {
                ConstValue::Integer(v) => Some(ConstValue::Integer(i32::from(v == 0))),
                ConstValue::Long(v) => Some(ConstValue::Integer(i32::from(v == 0))),
                _ => None,
            },
            _ => None,
        },
        Expr::Binary { op, lhs, rhs, .. } => {
            if matches!(op, crate::model::BinOp::Add)
                && (matches!(eval_local_const(lhs), Some(ConstValue::String(_)))
                    || matches!(eval_local_const(rhs), Some(ConstValue::String(_))))
            {
                let left = eval_local_const(lhs)?;
                let right = eval_local_const(rhs)?;
                let ls = match left {
                    ConstValue::String(value) => value,
                    other => const_display_local(&other, &simple_local_type(lhs))?,
                };
                let rs = match right {
                    ConstValue::String(value) => value,
                    other => const_display_local(&other, &simple_local_type(rhs))?,
                };
                return Some(ConstValue::String(format!("{ls}{rs}")));
            }
            let left = eval_local_const(lhs)?;
            let right = eval_local_const(rhs)?;
            if let (Some(l), Some(r)) = (const_to_i64_local(&left), const_to_i64_local(&right)) {
                let l = l as i32;
                let r = r as i32;
                let is_long =
                    matches!(left, ConstValue::Long(_)) || matches!(right, ConstValue::Long(_));
                let value = match op {
                    crate::model::BinOp::Add => l.wrapping_add(r),
                    crate::model::BinOp::Sub => l.wrapping_sub(r),
                    crate::model::BinOp::Mul => l.wrapping_mul(r),
                    crate::model::BinOp::Div if r != 0 => l.wrapping_div(r),
                    crate::model::BinOp::Rem if r != 0 => l.wrapping_rem(r),
                    crate::model::BinOp::And => l & r,
                    crate::model::BinOp::Or => l | r,
                    crate::model::BinOp::Xor => l ^ r,
                    crate::model::BinOp::Shl => l.wrapping_shl(r as u32),
                    crate::model::BinOp::Shr => l.wrapping_shr(r as u32),
                    crate::model::BinOp::Ushr => ((l as u32).wrapping_shr(r as u32)) as i32,
                    crate::model::BinOp::Eq => i32::from(l == r),
                    crate::model::BinOp::Ne => i32::from(l != r),
                    crate::model::BinOp::Lt => i32::from(l < r),
                    crate::model::BinOp::Le => i32::from(l <= r),
                    crate::model::BinOp::Gt => i32::from(l > r),
                    crate::model::BinOp::Ge => i32::from(l >= r),
                    _ => return None,
                };
                if is_long
                    && !matches!(
                        op,
                        crate::model::BinOp::Eq
                            | crate::model::BinOp::Ne
                            | crate::model::BinOp::Lt
                            | crate::model::BinOp::Le
                            | crate::model::BinOp::Gt
                            | crate::model::BinOp::Ge
                    )
                {
                    return Some(ConstValue::Long(i64::from(value)));
                }
                return Some(ConstValue::Integer(value));
            }
            let l = const_to_f64_local(&left)?;
            let r = const_to_f64_local(&right)?;
            let value = match op {
                crate::model::BinOp::Add => l + r,
                crate::model::BinOp::Sub => l - r,
                crate::model::BinOp::Mul => l * r,
                crate::model::BinOp::Div => l / r,
                crate::model::BinOp::Rem => l % r,
                _ => return None,
            };
            if matches!(left, ConstValue::Double(_)) || matches!(right, ConstValue::Double(_)) {
                Some(ConstValue::Double(value.to_bits()))
            } else {
                Some(ConstValue::Float((value as f32).to_bits()))
            }
        }
        Expr::Cast { expr, .. } => eval_local_const(expr),
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            let cond = eval_local_const(cond)?;
            if const_to_i64_local(&cond)? != 0 {
                eval_local_const(then_expr)
            } else {
                eval_local_const(else_expr)
            }
        }
        _ => None,
    }
}

pub(crate) fn collect_stmt_const_decls_block(
    block: &Block,
    out: &mut BTreeMap<String, (JType, ConstValue)>,
) {
    for statement in &block.statements {
        collect_stmt_const_decls(statement, out);
    }
}

pub(crate) fn collect_stmt_const_decls(
    statement: &Stmt,
    out: &mut BTreeMap<String, (JType, ConstValue)>,
) {
    match statement {
        Stmt::Block(block) => collect_stmt_const_decls_block(block, out),
        Stmt::LocalVar {
            ty,
            declarations,
            flags,
            ..
        } => {
            if flags & ACC_FINAL != 0 {
                for declaration in declarations {
                    if let Some(init) = &declaration.init
                        && let Some(value) = eval_local_const(init)
                    {
                        let mut declared_ty = ty.clone();
                        for _ in 0..declaration.dims {
                            declared_ty = JType::Array(alloc::boxed::Box::new(declared_ty));
                        }
                        if matches!(&declared_ty, JType::Object(name) if name == "var") {
                            declared_ty = simple_local_type(init);
                        }
                        out.entry(declaration.name.clone())
                            .or_insert((declared_ty, value));
                    }
                }
            }
        }
        Stmt::If {
            then_branch,
            else_branch,
            ..
        } => {
            collect_stmt_const_decls(then_branch, out);
            if let Some(else_branch) = else_branch {
                collect_stmt_const_decls(else_branch, out);
            }
        }
        Stmt::While { body, .. } | Stmt::DoWhile { body, .. } => {
            collect_stmt_const_decls(body, out);
        }
        Stmt::For { init, body, .. } => {
            for statement in init {
                collect_stmt_const_decls(statement, out);
            }
            collect_stmt_const_decls(body, out);
        }
        Stmt::EnhancedFor { body, .. } => collect_stmt_const_decls(body, out),
        Stmt::Try {
            body,
            catches,
            finally,
            ..
        } => {
            collect_stmt_const_decls_block(body, out);
            for catch in catches {
                collect_stmt_const_decls_block(&catch.body, out);
            }
            if let Some(finally) = finally {
                collect_stmt_const_decls_block(finally, out);
            }
        }
        Stmt::Switch { cases, .. } => {
            for case in cases {
                for statement in &case.statements {
                    collect_stmt_const_decls(statement, out);
                }
            }
        }
        _ => {}
    }
}

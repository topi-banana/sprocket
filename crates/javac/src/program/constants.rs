use super::*;

pub(crate) fn annotation_value_from_const(
    value: &ConstValue,
    ty: &JType,
) -> Option<AnnotationValue> {
    match (ty, value) {
        (JType::Boolean, ConstValue::Integer(v)) => Some(AnnotationValue::Bool(*v != 0)),
        (JType::Char, ConstValue::Integer(v)) => Some(AnnotationValue::Char(*v as u16)),
        (JType::Byte | JType::Short | JType::Int, ConstValue::Integer(v)) => {
            Some(AnnotationValue::Int(*v))
        }
        (JType::Long, ConstValue::Long(v)) => Some(AnnotationValue::Long(*v)),
        (JType::Float, ConstValue::Float(bits)) => Some(AnnotationValue::Float(*bits)),
        (JType::Double, ConstValue::Double(bits)) => Some(AnnotationValue::Double(*bits)),
        (JType::Object(name), ConstValue::String(value)) if name == "java/lang/String" => {
            Some(AnnotationValue::String(value.clone()))
        }
        _ => None,
    }
}

pub(crate) fn rewrite_annotation_value(
    value: &mut AnnotationValue,
    constants: &BTreeMap<(String, String), AnnotationValue>,
) {
    match value {
        AnnotationValue::Enum(owner, name) => {
            let internal = owner
                .strip_prefix('L')
                .and_then(|text| text.strip_suffix(';'))
                .unwrap_or(owner);
            if let Some(replacement) = constants.get(&(internal.to_string(), name.clone())) {
                *value = replacement.clone();
            }
        }
        AnnotationValue::Annotation(decl) => rewrite_annotation_decl(decl, constants),
        AnnotationValue::Array(items) => {
            for item in items {
                rewrite_annotation_value(item, constants);
            }
        }
        _ => {}
    }
}

pub(crate) fn rewrite_annotation_decl(
    decl: &mut AnnotationDecl,
    constants: &BTreeMap<(String, String), AnnotationValue>,
) {
    for (_, value) in &mut decl.values {
        rewrite_annotation_value(value, constants);
    }
}

pub(crate) fn resolve_annotation_constants(classes: &mut [ClassDecl]) {
    let mut constants: BTreeMap<(String, String), AnnotationValue> = BTreeMap::new();
    for class in classes.iter() {
        for field in &class.fields {
            if let Some(value) = &field.constant
                && let Some(annotation_value) = annotation_value_from_const(value, &field.ty)
            {
                constants.insert(
                    (class.internal_name.clone(), field.name.clone()),
                    annotation_value,
                );
            }
        }
    }
    if constants.is_empty() {
        return;
    }
    for class in classes {
        for decl in class
            .annotations
            .iter_mut()
            .chain(class.invisible_annotations.iter_mut())
        {
            rewrite_annotation_decl(decl, &constants);
        }
        for field in &mut class.fields {
            for decl in field
                .annotations
                .iter_mut()
                .chain(field.invisible_annotations.iter_mut())
            {
                rewrite_annotation_decl(decl, &constants);
            }
        }
        for method in &mut class.methods {
            for decl in method
                .annotations
                .iter_mut()
                .chain(method.invisible_annotations.iter_mut())
            {
                rewrite_annotation_decl(decl, &constants);
            }
            if let Some(value) = method.annotation_default.as_mut() {
                rewrite_annotation_value(value, &constants);
            }
            for param in &mut method.params {
                for decl in param
                    .annotations
                    .iter_mut()
                    .chain(param.invisible_annotations.iter_mut())
                {
                    rewrite_annotation_decl(decl, &constants);
                }
            }
        }
    }
}

pub(crate) fn propagate_constants(classes: &mut [ClassDecl]) {
    for class_index in 0..classes.len() {
        let mut field_index = 0usize;
        while field_index < classes[class_index].fields.len() {
            let field = &classes[class_index].fields[field_index];
            if field.flags & ACC_STATIC == 0
                || field.flags & ACC_FINAL == 0
                || field.constant.is_some()
            {
                field_index += 1;
                continue;
            }
            let name = field.name.clone();
            let ty = field.ty.clone();
            let init_expr = classes[class_index]
                .static_init
                .iter()
                .find_map(|item| match item {
                    InitItem::Field {
                        name: item_name,
                        expr,
                        ..
                    } if *item_name == name => Some(expr.clone()),
                    _ => None,
                });
            let value = init_expr.and_then(|expr| {
                let class = &classes[class_index];
                let value = eval_class_const_local(&expr, class, classes)?;
                coerce_field_const(value, &ty)
            });
            if let Some(value) = value {
                classes[class_index].fields[field_index].constant = Some(value);
                classes[class_index].static_init.retain(|item| {
                    !matches!(item, InitItem::Field { name: item_name, .. } if *item_name == name)
                });
            }
            field_index += 1;
        }
    }
}

pub(crate) fn class_inside_local(class: &ClassDecl, classes: &[ClassDecl]) -> bool {
    if class.is_local && class.enclosing_method.is_some() {
        return true;
    }
    let mut current = class.outer.clone();
    let mut guard = 0;
    while let Some(name) = current {
        guard += 1;
        if guard > 32 {
            break;
        }
        let Some(outer) = classes.iter().find(|item| item.internal_name == name) else {
            break;
        };
        if outer.is_local && outer.enclosing_method.is_some() {
            return true;
        }
        current = outer.outer.clone();
    }
    false
}

pub(crate) fn is_const_expr(expr: &Expr) -> bool {
    match expr {
        Expr::IntLit(..)
        | Expr::LongLit(..)
        | Expr::FloatLit(..)
        | Expr::DoubleLit(..)
        | Expr::CharLit(..)
        | Expr::BoolLit(..)
        | Expr::StringLit(..) => true,
        Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => is_const_expr(expr),
        Expr::Binary { lhs, rhs, .. } => is_const_expr(lhs) && is_const_expr(rhs),
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => is_const_expr(cond) && is_const_expr(then_expr) && is_const_expr(else_expr),
        _ => false,
    }
}

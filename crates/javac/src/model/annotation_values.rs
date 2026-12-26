use super::*;

pub(crate) fn extract_annotations(
    node: &SyntaxNode,
    ctx: &mut ExtractContext<'_>,
) -> (Vec<AnnotationDecl>, Vec<AnnotationDecl>, bool) {
    let mut visible = Vec::new();
    let mut invisible = Vec::new();
    let mut deprecated = false;
    for modifier in node.children_nodes(SyntaxKind::Modifier) {
        let Some(annotation) = modifier.child_node(SyntaxKind::Annotation) else {
            continue;
        };
        let Some(decl) = extract_annotation_decl(&annotation, ctx) else {
            continue;
        };
        if decl.descriptor == "Ljava/lang/Deprecated;" {
            deprecated = true;
        }
        let internal = decl
            .descriptor
            .strip_prefix('L')
            .and_then(|text| text.strip_suffix(';'))
            .unwrap_or(&decl.descriptor)
            .to_string();
        match annotation_retention(ctx.resolver, &internal) {
            0 => {}
            1 => invisible.push(decl),
            _ => visible.push(decl),
        }
    }
    (
        group_repeatable_annotations(visible, ctx),
        group_repeatable_annotations(invisible, ctx),
        deprecated,
    )
}
pub(crate) fn extract_annotation_decl(
    node: &SyntaxNode,
    ctx: &mut ExtractContext<'_>,
) -> Option<AnnotationDecl> {
    let name = node
        .child_node(SyntaxKind::QualifiedName)
        .map_or_else(String::new, |name| non_trivia_text(&name));
    let internal = ctx.resolver.resolve_name(&name);
    let descriptor = format!("L{internal};");
    let mut values = Vec::new();
    if let Some(args) = node.child_node(SyntaxKind::AnnotationArgs)
        && let Some(list) = args.child_node(SyntaxKind::AnnotationValueList)
    {
        for value_node in list.children_nodes(SyntaxKind::AnnotationValue) {
            let mut element_name = value_node
                .child_token(SyntaxKind::Ident)
                .map_or_else(|| "value".to_string(), |token| token.text().to_string());
            let Some(inner) = value_node.first_child_node() else {
                continue;
            };
            let value = match inner.kind() {
                SyntaxKind::Annotation => {
                    extract_annotation_decl(inner, ctx).map(AnnotationValue::Annotation)
                }
                SyntaxKind::ArrayInit => {
                    Some(AnnotationValue::Array(extract_annotation_array(inner, ctx)))
                }
                SyntaxKind::Expr => extract_expr(inner, ctx).and_then(|expr| {
                    if let Expr::Assign {
                        op: AssignOp::Assign,
                        lhs,
                        rhs,
                        ..
                    } = expr
                    {
                        if let Expr::Name(name, _) = lhs.as_ref() {
                            element_name = name.clone();
                        }
                        eval_annotation_expr(&rhs, ctx)
                    } else {
                        eval_annotation_expr(&expr, ctx)
                    }
                }),
                _ => None,
            };
            if let Some(value) = value {
                values.push((element_name, value));
            }
        }
    }
    for (name, value) in &mut values {
        let key = format!("{descriptor}|{name}");
        if ctx.resolver.array_annotation_elements.contains(&key)
            && !matches!(value, AnnotationValue::Array(_))
        {
            let inner = value.clone();
            *value = AnnotationValue::Array(vec![inner]);
        }
    }
    Some(AnnotationDecl { descriptor, values })
}
pub(crate) fn extract_annotation_array(
    node: &SyntaxNode,
    ctx: &mut ExtractContext<'_>,
) -> Vec<AnnotationValue> {
    let mut values = Vec::new();
    let Some(list) = node.child_node(SyntaxKind::ArrayInitList) else {
        return values;
    };
    for element in list.children_nodes(SyntaxKind::ArrayInitElement) {
        let Some(inner) = element.first_child_node() else {
            continue;
        };
        let value = match inner.kind() {
            SyntaxKind::ArrayInit => {
                Some(AnnotationValue::Array(extract_annotation_array(inner, ctx)))
            }
            SyntaxKind::Annotation => {
                extract_annotation_decl(inner, ctx).map(AnnotationValue::Annotation)
            }
            _ => extract_expr(inner, ctx).and_then(|expr| eval_annotation_expr(&expr, ctx)),
        };
        if let Some(value) = value {
            values.push(value);
        }
    }
    values
}
pub(crate) fn class_literal_class_name(ty: &JType) -> String {
    match ty {
        JType::Object(name) => format!("L{name};"),
        other => other.descriptor(),
    }
}
pub(crate) fn expr_has_long(expr: &Expr) -> bool {
    match expr {
        Expr::LongLit(..) => true,
        Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => expr_has_long(expr),
        Expr::Binary { lhs, rhs, .. } => expr_has_long(lhs) || expr_has_long(rhs),
        _ => false,
    }
}
pub(crate) fn expr_is_float(expr: &Expr) -> bool {
    match expr {
        Expr::FloatLit(..) => true,
        Expr::Cast {
            ty: JType::Float, ..
        } => true,
        Expr::Unary { expr, .. } => expr_is_float(expr),
        Expr::Binary {
            lhs,
            rhs,
            op: BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem,
            ..
        } => expr_is_float(lhs) || expr_is_float(rhs),
        _ => false,
    }
}
pub(crate) fn expr_is_double(expr: &Expr) -> bool {
    match expr {
        Expr::DoubleLit(..) => true,
        Expr::Cast {
            ty: JType::Double, ..
        } => true,
        Expr::Unary { expr, .. } => expr_is_double(expr),
        Expr::Binary {
            lhs,
            rhs,
            op: BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem,
            ..
        } => expr_is_double(lhs) || expr_is_double(rhs),
        _ => false,
    }
}
pub(crate) fn dotted_expr_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Name(name, _) => Some(name.clone()),
        Expr::Field { receiver, name, .. } => {
            let mut base = dotted_expr_name(receiver)?;
            base.push('.');
            base.push_str(name);
            Some(base)
        }
        _ => None,
    }
}
pub(crate) fn annotation_enum_owner(name: &str, ctx: &ExtractContext<'_>) -> Option<String> {
    if let Some(owner) = ctx.resolver.static_imports.get(name) {
        if crate::jdk_lookup::find_field_in_hierarchy(owner, name).is_some() || !owner.is_empty() {
            return Some(owner.clone());
        }
    }
    for owner in ctx.resolver.static_wildcard_imports.iter().rev() {
        if crate::jdk_lookup::find_field_in_hierarchy(owner, name).is_some() {
            return Some(owner.clone());
        }
    }
    for owner in [
        "java/lang/annotation/RetentionPolicy",
        "java/lang/annotation/ElementType",
    ] {
        if crate::jdk_lookup::find_field_in_hierarchy(owner, name).is_some() {
            return Some(owner.to_string());
        }
    }
    None
}

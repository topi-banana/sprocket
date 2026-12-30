use super::*;

pub(crate) fn extract_method(
    node: &SyntaxNode,
    ctx: &mut ExtractContext<'_>,
) -> Option<MethodDecl> {
    let saved_names = ctx.type_var_names.clone();
    let saved_erasures = ctx.type_var_erasures.clone();
    let mut flags = parse_modifiers(node);
    if has_varargs(node) {
        flags |= ACC_VARARGS;
    }
    let name = node
        .child_token(SyntaxKind::Ident)
        .map(|token| token.text().to_string())?;
    let type_params_sig = enter_type_params(node, ctx);
    let return_ty = node
        .child_node(SyntaxKind::TypeRef)
        .map_or(JType::Void, |ty| type_from_ref(&ty, ctx));
    let params = extract_params(node, ctx);
    let descriptor = make_descriptor(&params, &return_ty);
    let (throws, throws_signatures) = extract_throws(node, ctx);
    let generic_throws =
        node.child_node(SyntaxKind::ThrowsClause)
            .map_or_else(Vec::new, |clause| {
                clause.child_node(SyntaxKind::TypeList).map_or_else(
                    || clause.children_nodes(SyntaxKind::TypeRef),
                    |list| list.children_nodes(SyntaxKind::TypeRef),
                )
            });
    let throws_generic = generic_throws
        .iter()
        .any(|ty| type_ref_has_generics(ty, ctx));
    let generic_throws_signatures: Vec<String> = if throws_generic {
        throws_signatures.clone()
    } else {
        Vec::new()
    };
    let signature = method_signature(
        node,
        ctx,
        type_params_sig.as_deref(),
        &return_ty,
        &descriptor,
        &generic_throws_signatures,
        throws_generic,
    );
    let body_node = node.child_node(SyntaxKind::Block);
    let previous_method = ctx.current_method.clone();
    ctx.current_method = Some((name.clone(), descriptor.clone(), flags & ACC_STATIC != 0));
    let body = body_node
        .as_ref()
        .and_then(|block| extract_block(block, ctx));
    ctx.current_method = previous_method;
    let line = ctx.lines.line(node.range().start());
    let closing_line = body_node.as_ref().map_or(line, |block| {
        block
            .child_token(SyntaxKind::RBrace)
            .map_or(line, |token| ctx.lines.line(token.range().start()))
    });
    let (annotations, invisible_annotations, mut deprecated) = extract_annotations(node, ctx);
    deprecated |= has_deprecated_doc_comment(ctx.source, node.range().start());
    let annotation_default = extract_annotation_default(node, &return_ty, ctx);
    let result = Some(MethodDecl {
        name,
        flags,
        return_ty,
        params,
        body,
        line,
        closing_line,
        is_constructor: false,
        synthetic_default: false,
        descriptor,
        signature,
        throws,
        annotations,
        invisible_annotations,
        deprecated,
        annotation_default,
        enum_synthetic: 0,
        bridge: None,
        accessor: None,
    });
    ctx.type_var_names = saved_names;
    ctx.type_var_erasures = saved_erasures;
    result
}
fn has_explicit_constructor_invocation(body_node: &SyntaxNode) -> bool {
    for statement in body_node.children_nodes(SyntaxKind::Statement) {
        let Some(concrete) = statement.first_child_node() else {
            continue;
        };
        if concrete.kind() != SyntaxKind::ExprStmt {
            continue;
        }
        let Some(expr_node) = concrete.child_node(SyntaxKind::Expr) else {
            continue;
        };
        let expr = if expr_node.kind() == SyntaxKind::Expr {
            expr_node.first_child_node().unwrap_or(&expr_node)
        } else {
            &expr_node
        };
        if expr.kind() != SyntaxKind::CallExpr {
            continue;
        }
        let Some(callee_node) = expr.child_node(SyntaxKind::Expr) else {
            continue;
        };
        let callee = if callee_node.kind() == SyntaxKind::Expr {
            callee_node.first_child_node().unwrap_or(&callee_node)
        } else {
            &callee_node
        };
        if matches!(callee.kind(), SyntaxKind::SuperExpr | SyntaxKind::ThisExpr) {
            return true;
        }
        if callee.kind() == SyntaxKind::FieldAccessExpr {
            let text = non_trivia_text(callee);
            if text.trim_end().ends_with("super") || text.trim_end().ends_with("this") {
                return true;
            }
        }
    }
    false
}

pub(crate) fn extract_constructor(
    node: &SyntaxNode,
    ctx: &mut ExtractContext<'_>,
) -> Option<MethodDecl> {
    let saved_names = ctx.type_var_names.clone();
    let saved_erasures = ctx.type_var_erasures.clone();
    let mut flags = parse_modifiers(node);
    if has_varargs(node) {
        flags |= ACC_VARARGS;
    }
    let type_params_sig = enter_type_params(node, ctx);
    let params = extract_params(node, ctx);
    let descriptor = make_descriptor(&params, &JType::Void);
    let (throws, throws_signatures) = extract_throws(node, ctx);
    let generic_throws =
        node.child_node(SyntaxKind::ThrowsClause)
            .map_or_else(Vec::new, |clause| {
                clause.child_node(SyntaxKind::TypeList).map_or_else(
                    || clause.children_nodes(SyntaxKind::TypeRef),
                    |list| list.children_nodes(SyntaxKind::TypeRef),
                )
            });
    let throws_generic = generic_throws
        .iter()
        .any(|ty| type_ref_has_generics(ty, ctx));
    let generic_throws_signatures: Vec<String> = if throws_generic {
        throws_signatures.clone()
    } else {
        Vec::new()
    };
    let signature = method_signature(
        node,
        ctx,
        type_params_sig.as_deref(),
        &JType::Void,
        &descriptor,
        &generic_throws_signatures,
        throws_generic,
    );
    let body_node = node.child_node(SyntaxKind::Block);
    let previous_method = ctx.current_method.clone();
    let previous_ctor_prologue = ctx.in_ctor_prologue;
    ctx.current_method = Some(("<init>".into(), descriptor.clone(), false));
    ctx.in_ctor_prologue = body_node
        .as_ref()
        .is_some_and(has_explicit_constructor_invocation);
    let body = body_node
        .as_ref()
        .and_then(|block| extract_block(block, ctx));
    ctx.in_ctor_prologue = previous_ctor_prologue;
    ctx.current_method = previous_method;
    let line = ctx.lines.line(node.range().start());
    let closing_line = body_node.as_ref().map_or(line, |block| {
        block
            .child_token(SyntaxKind::RBrace)
            .map_or(line, |token| ctx.lines.line(token.range().start()))
    });
    let (annotations, invisible_annotations, mut deprecated) = extract_annotations(node, ctx);
    deprecated |= has_deprecated_doc_comment(ctx.source, node.range().start());
    let result = Some(MethodDecl {
        name: "<init>".into(),
        flags,
        return_ty: JType::Void,
        params,
        body,
        line,
        closing_line,
        is_constructor: true,
        synthetic_default: false,
        descriptor,
        signature,
        throws,
        annotations,
        invisible_annotations,
        deprecated,
        annotation_default: None,
        enum_synthetic: 0,
        bridge: None,
        accessor: None,
    });
    ctx.type_var_names = saved_names;
    ctx.type_var_erasures = saved_erasures;
    result
}
pub(crate) fn extract_params(node: &SyntaxNode, ctx: &mut ExtractContext<'_>) -> Vec<Param> {
    let mut params = Vec::new();
    let Some(list) = node.child_node(SyntaxKind::ParamList) else {
        return params;
    };
    for param in list.children_nodes(SyntaxKind::Param) {
        let Some(name_token) = param.child_token(SyntaxKind::Ident) else {
            // Receiver parameter (`Type this`): not part of the descriptor.
            continue;
        };
        let name = name_token.text().to_string();
        let mut ty = param
            .child_node(SyntaxKind::TypeRef)
            .map_or(JType::Object("java/lang/Object".into()), |ty| {
                type_from_ref(&ty, ctx)
            });
        ty = wrap_array(ty, trailing_array_dims(&param));
        if param.child_token(SyntaxKind::Ellipsis).is_some() {
            ty = JType::Array(Box::new(ty));
        }
        let (annotations, invisible_annotations, _) = extract_annotations(&param, ctx);
        params.push(Param {
            name,
            ty,
            synthetic: false,
            synthetic_flags: 0,
            param_flags: parse_modifiers(&param) & ACC_FINAL,
            annotations,
            invisible_annotations,
        });
    }
    params
}
pub(crate) fn make_descriptor(params: &[Param], return_ty: &JType) -> String {
    let mut descriptor = String::from("(");
    for param in params {
        descriptor.push_str(&param.ty.descriptor());
    }
    descriptor.push(')');
    descriptor.push_str(&return_ty.descriptor());
    descriptor
}
pub(crate) fn parse_modifiers(node: &SyntaxNode) -> u16 {
    let mut flags = 0u16;
    for modifier in node.children_nodes(SyntaxKind::Modifier) {
        let Some(token) = modifier.first_token() else {
            continue;
        };
        flags |= match token.kind() {
            SyntaxKind::KwPublic => ACC_PUBLIC,
            SyntaxKind::KwPrivate => ACC_PRIVATE,
            SyntaxKind::KwProtected => ACC_PROTECTED,
            SyntaxKind::KwStatic => ACC_STATIC,
            SyntaxKind::KwFinal => ACC_FINAL,
            SyntaxKind::KwAbstract => ACC_ABSTRACT,
            SyntaxKind::KwNative => ACC_NATIVE,
            SyntaxKind::KwSynchronized => ACC_SYNCHRONIZED,
            SyntaxKind::KwTransient => ACC_TRANSIENT,
            SyntaxKind::KwVolatile => ACC_VOLATILE,
            SyntaxKind::KwStrictfp => 0,
            _ => 0,
        };
    }
    flags
}
pub(crate) fn parse_sealed_modifier(node: &SyntaxNode) -> bool {
    node.children_nodes(SyntaxKind::Modifier)
        .iter()
        .any(|modifier| {
            modifier
                .first_token()
                .is_some_and(|token| token.kind() == SyntaxKind::KwSealed)
        })
}
pub(crate) fn trailing_array_dims(node: &SyntaxNode) -> usize {
    node.children()
        .iter()
        .filter_map(|child| child.as_token())
        .filter(|token| token.kind() == SyntaxKind::LBracket)
        .count()
}
pub(crate) fn wrap_array(ty: JType, dims: usize) -> JType {
    let mut result = ty;
    for _ in 0..dims {
        result = JType::Array(Box::new(result));
    }
    result
}

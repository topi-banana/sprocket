use super::*;

pub(crate) fn declaration_start_line(
    node: &SyntaxNode,
    fallback: u32,
    ctx: &ExtractContext<'_>,
) -> u32 {
    for modifier in node.children_nodes(SyntaxKind::Modifier) {
        if let Some(token) = modifier.first_token() {
            return ctx.lines.line(token.range().start());
        }
    }
    fallback
}
pub(crate) fn extract_field(
    node: &SyntaxNode,
    fields: &mut Vec<FieldDecl>,
    static_init: &mut Vec<InitItem>,
    instance_init: &mut Vec<InitItem>,
    ctx: &mut ExtractContext<'_>,
    interface_member: bool,
) {
    let mut flags = parse_modifiers(node);
    if interface_member {
        flags |= ACC_PUBLIC | ACC_STATIC | ACC_FINAL;
    }
    let (annotations, invisible_annotations, mut deprecated) = extract_annotations(node, ctx);
    deprecated |= has_deprecated_doc_comment(ctx.source, node.range().start());
    let ty_node = node.child_node(SyntaxKind::TypeRef);
    let ty = ty_node
        .as_ref()
        .map_or(JType::Object("java/lang/Object".into()), |ty| {
            type_from_ref(ty, ctx)
        });
    let base_signature = ty_node.as_ref().map(|ty| type_signature(ty, ctx));
    let Some(decls) = node.child_node(SyntaxKind::VarDeclList) else {
        return;
    };
    let declaration_line = ctx.lines.line(node.range().start());
    let static_line = node
        .children_nodes(SyntaxKind::Modifier)
        .into_iter()
        .find(|modifier| modifier.child_node(SyntaxKind::Annotation).is_none())
        .and_then(|modifier| modifier.first_token())
        .map(|token| ctx.lines.line(token.range().start()))
        .or_else(|| {
            node.child_node(SyntaxKind::TypeRef)
                .map(|ty| ctx.lines.line(ty.range().start()))
        })
        .unwrap_or(declaration_line);
    for declarator in decls.children_nodes(SyntaxKind::VarDeclarator) {
        let Some(name_token) = declarator.child_token(SyntaxKind::Ident) else {
            continue;
        };
        let name = name_token.text().to_string();
        let dims = trailing_array_dims(&declarator);
        let field_ty = wrap_array(ty.clone(), dims);
        let field_signature = base_signature.as_ref().and_then(|base| {
            let mut full = String::new();
            for _ in 0..dims {
                full.push('[');
            }
            full.push_str(base);
            (full != field_ty.descriptor()).then_some(full)
        });
        let line = if flags & ACC_STATIC != 0 {
            static_line
        } else {
            declaration_line
        };
        let init = declarator
            .child_node(SyntaxKind::Expr)
            .and_then(|expr| extract_expr(&expr, ctx));
        let is_final = flags & ACC_FINAL != 0;
        let mut constant = None;
        if is_final {
            if let Some(expr) = &init {
                let resolved = replace_field_constants(expr, fields);
                constant = constant_value(&resolved, &field_ty);
            }
        }
        let constant_init = if is_final { init.clone() } else { None };
        fields.push(FieldDecl {
            name,
            ty: field_ty.clone(),
            flags,
            constant,
            constant_init,
            signature: field_signature,
            annotations: annotations.clone(),
            invisible_annotations: invisible_annotations.clone(),
            deprecated,
        });
        if let Some(expr) = init {
            let is_constant = flags & ACC_STATIC != 0
                && fields.last().is_some_and(|field| field.constant.is_some());
            if !is_constant {
                let item = InitItem::Field {
                    name: fields
                        .last()
                        .map_or_else(String::new, |field| field.name.clone()),
                    ty: field_ty.clone(),
                    expr,
                    line,
                };
                if flags & ACC_STATIC != 0 {
                    static_init.push(item);
                } else {
                    instance_init.push(item);
                }
            }
        }
    }
}
pub(crate) fn has_varargs(node: &SyntaxNode) -> bool {
    node.child_node(SyntaxKind::ParamList).is_some_and(|list| {
        list.children_nodes(SyntaxKind::Param)
            .last()
            .is_some_and(|param| param.child_token(SyntaxKind::Ellipsis).is_some())
    })
}

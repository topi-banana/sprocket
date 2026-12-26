use super::*;

pub(crate) fn extract_enum_constants(
    body: &SyntaxNode,
    enum_type: &JType,
    ctx: &mut ExtractContext<'_>,
) -> (Vec<EnumConstantInfo>, Vec<FieldDecl>) {
    let mut enum_constants = Vec::new();
    let mut fields = Vec::new();
    if let Some(list) = body.child_node(SyntaxKind::EnumConstantList) {
        for constant in list.children_nodes(SyntaxKind::EnumConstant) {
            let Some(const_name) = constant.child_token(SyntaxKind::Ident) else {
                continue;
            };
            if constant.child_node(SyntaxKind::ClassBody).is_some() {
                ctx.error(&constant, "enum constant class bodies are not supported");
                continue;
            }
            let const_line = ctx.lines.line(constant.range().start());
            let mut args = Vec::new();
            if let Some(arg_list) = constant.child_node(SyntaxKind::ArgList) {
                for arg in arg_list.children_nodes(SyntaxKind::Expr) {
                    if let Some(expr) = extract_expr(&arg, ctx) {
                        args.push(expr);
                    }
                }
            }
            let const_text = const_name.text().to_string();
            let (const_annotations, const_invisible_annotations, mut const_deprecated) =
                extract_annotations(&constant, ctx);
            const_deprecated |= has_deprecated_doc_comment(ctx.source, constant.range().start());
            enum_constants.push(EnumConstantInfo {
                name: const_text.clone(),
                line: const_line,
                args,
            });
            fields.push(FieldDecl {
                name: const_text,
                ty: enum_type.clone(),
                flags: ACC_PUBLIC | ACC_STATIC | ACC_FINAL | ACC_ENUM,
                constant: None,
                constant_init: None,
                signature: None,
                annotations: const_annotations,
                invisible_annotations: const_invisible_annotations,
                deprecated: const_deprecated,
            });
        }
    }
    (enum_constants, fields)
}

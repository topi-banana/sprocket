use super::*;

pub(crate) fn enter_type_params(node: &SyntaxNode, ctx: &mut ExtractContext<'_>) -> Option<String> {
    let list = node.child_node(SyntaxKind::TypeParamList)?;
    for param in list.children_nodes(SyntaxKind::TypeParam) {
        if let Some(name) = param.child_token(SyntaxKind::Ident) {
            let text = name.text().to_string();
            ctx.type_var_names.push(text.clone());
            ctx.type_var_erasures
                .insert(text, JType::Object("java/lang/Object".into()));
        }
    }
    let max_passes = list
        .children_nodes(SyntaxKind::TypeParam)
        .len()
        .saturating_add(1)
        .min(256);
    for _ in 0..max_passes {
        let mut erasures = Vec::new();
        for param in list.children_nodes(SyntaxKind::TypeParam) {
            let Some(name) = param.child_token(SyntaxKind::Ident) else {
                continue;
            };
            let erased = param
                .children_nodes(SyntaxKind::TypeRef)
                .first()
                .map_or_else(
                    || JType::Object("java/lang/Object".into()),
                    |ty| type_from_ref(ty, ctx),
                );
            erasures.push((name.text().to_string(), erased));
        }
        let mut changed = false;
        for (name, ty) in erasures {
            if ctx.type_var_erasures.get(&name) != Some(&ty) {
                ctx.type_var_erasures.insert(name, ty);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    Some(type_params_signature(&list, ctx))
}
pub(crate) fn extract_throws(
    node: &SyntaxNode,
    ctx: &mut ExtractContext<'_>,
) -> (Vec<String>, Vec<String>) {
    let mut thrown = Vec::new();
    let mut signatures = Vec::new();
    if let Some(clause) = node.child_node(SyntaxKind::ThrowsClause) {
        let types = clause.child_node(SyntaxKind::TypeList).map_or_else(
            || clause.children_nodes(SyntaxKind::TypeRef),
            |list| list.children_nodes(SyntaxKind::TypeRef),
        );
        for ty in types {
            match type_from_ref(&ty, ctx) {
                JType::Object(name) => thrown.push(name),
                other => thrown.push(other.descriptor()),
            }
            signatures.push(format!("^{}", type_signature(&ty, ctx)));
        }
    }
    (thrown, signatures)
}
pub(crate) fn params_signature(node: &SyntaxNode, ctx: &ExtractContext<'_>) -> String {
    let mut out = String::from("(");
    if let Some(list) = node.child_node(SyntaxKind::ParamList) {
        for param in list.children_nodes(SyntaxKind::Param) {
            if param.child_token(SyntaxKind::Ident).is_none() {
                continue;
            }
            let sig = param.child_node(SyntaxKind::TypeRef).map_or_else(
                || "Ljava/lang/Object;".to_string(),
                |ty| type_signature(&ty, ctx),
            );
            let mut prefix = String::new();
            let dims = trailing_array_dims(&param);
            for _ in 0..dims {
                prefix.push('[');
            }
            if param.child_token(SyntaxKind::Ellipsis).is_some() {
                prefix.push('[');
            }
            out.push_str(&prefix);
            out.push_str(&sig);
        }
    }
    out.push(')');
    out
}
pub(crate) fn method_signature(
    node: &SyntaxNode,
    ctx: &ExtractContext<'_>,
    type_params_sig: Option<&str>,
    return_ty: &JType,
    descriptor: &str,
    throws_signatures: &[String],
    throws_generic: bool,
) -> Option<String> {
    let params = params_signature(node, ctx);
    let return_sig = if *return_ty == JType::Void && node.kind() == SyntaxKind::ConstructorDecl {
        "V".to_string()
    } else {
        node.child_node(SyntaxKind::TypeRef)
            .map_or_else(|| return_ty.descriptor(), |ty| type_signature(&ty, ctx))
    };
    let mut base = String::new();
    if let Some(tp) = type_params_sig {
        base.push_str(tp);
    }
    base.push_str(&params);
    base.push_str(&return_sig);
    if base == descriptor && !throws_generic {
        return None;
    }
    for throw in throws_signatures {
        base.push_str(throw);
    }
    Some(base)
}

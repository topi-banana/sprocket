use super::*;

pub(crate) fn extract_array_init_elements(
    node: &SyntaxNode,
    ctx: &mut ExtractContext<'_>,
) -> Vec<Expr> {
    let mut elements = Vec::new();
    let Some(list) = node.child_node(SyntaxKind::ArrayInitList) else {
        return elements;
    };
    for element in list.children_nodes(SyntaxKind::ArrayInitElement) {
        let Some(inner) = element.first_child_node() else {
            continue;
        };
        if inner.kind() == SyntaxKind::ArrayInit {
            let line = ctx.lines.line(inner.range().start());
            elements.push(Expr::ArrayInit {
                elements: extract_array_init_elements(inner, ctx),
                line,
            });
        } else if let Some(expr) = extract_expr(inner, ctx) {
            elements.push(expr);
        }
    }
    elements
}

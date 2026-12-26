use super::*;

pub(crate) fn extract_unary_expr(
    concrete: &SyntaxNode,
    line: u32,
    ctx: &mut ExtractContext<'_>,
) -> Option<Expr> {
    let op_node = concrete.child_node(SyntaxKind::UnaryOp)?;
    let op = match op_node.first_token()?.text() {
        "+" => UnaryOp::Plus,
        "-" => UnaryOp::Minus,
        "!" => UnaryOp::Not,
        "~" => UnaryOp::BitNot,
        "++" => UnaryOp::PreInc,
        "--" => UnaryOp::PreDec,
        _ => return None,
    };
    let expr = extract_expr(&concrete.child_node(SyntaxKind::Expr)?, ctx)?;
    Some(Expr::Unary {
        op,
        expr: Box::new(expr),
        line,
    })
}

pub(crate) fn extract_postfix_expr(
    concrete: &SyntaxNode,
    line: u32,
    ctx: &mut ExtractContext<'_>,
) -> Option<Expr> {
    let op_node = concrete.child_node(SyntaxKind::PostfixOp)?;
    let op = match op_node.first_token()?.text() {
        "++" => UnaryOp::PostInc,
        "--" => UnaryOp::PostDec,
        _ => return None,
    };
    let expr = extract_expr(&concrete.child_node(SyntaxKind::Expr)?, ctx)?;
    Some(Expr::Unary {
        op,
        expr: Box::new(expr),
        line,
    })
}

pub(crate) fn extract_binary_expr(
    concrete: &SyntaxNode,
    line: u32,
    ctx: &mut ExtractContext<'_>,
) -> Option<Expr> {
    let mut exprs = concrete.children_nodes(SyntaxKind::Expr);
    if exprs.len() < 2 {
        return None;
    }
    let rhs = exprs.pop()?;
    let lhs = exprs.pop()?;
    let op_node = concrete.child_node(SyntaxKind::BinaryOp)?;
    let op = match op_node.first_token()?.text() {
        "+" => BinOp::Add,
        "-" => BinOp::Sub,
        "*" => BinOp::Mul,
        "/" => BinOp::Div,
        "%" => BinOp::Rem,
        "<<" => BinOp::Shl,
        ">>" => BinOp::Shr,
        ">>>" => BinOp::Ushr,
        "&" => BinOp::And,
        "|" => BinOp::Or,
        "^" => BinOp::Xor,
        "==" => BinOp::Eq,
        "!=" => BinOp::Ne,
        "<" => BinOp::Lt,
        "<=" => BinOp::Le,
        ">" => BinOp::Gt,
        ">=" => BinOp::Ge,
        "&&" => BinOp::AndAnd,
        "||" => BinOp::OrOr,
        _ => return None,
    };
    Some(Expr::Binary {
        op,
        lhs: Box::new(extract_expr(&lhs, ctx)?),
        rhs: Box::new(extract_expr(&rhs, ctx)?),
        line,
    })
}

pub(crate) fn extract_assignment_expr(
    concrete: &SyntaxNode,
    line: u32,
    ctx: &mut ExtractContext<'_>,
) -> Option<Expr> {
    let mut exprs = concrete.children_nodes(SyntaxKind::Expr);
    if exprs.len() < 2 {
        return None;
    }
    let rhs = exprs.pop()?;
    let lhs = exprs.pop()?;
    let op_node = concrete.child_node(SyntaxKind::AssignOp)?;
    let op = match op_node.first_token()?.text() {
        "=" => AssignOp::Assign,
        "+=" => AssignOp::AddAssign,
        "-=" => AssignOp::SubAssign,
        "*=" => AssignOp::MulAssign,
        "/=" => AssignOp::DivAssign,
        "%=" => AssignOp::RemAssign,
        "&=" => AssignOp::AndAssign,
        "|=" => AssignOp::OrAssign,
        "^=" => AssignOp::XorAssign,
        "<<=" => AssignOp::ShlAssign,
        ">>=" => AssignOp::ShrAssign,
        ">>>=" => AssignOp::UshrAssign,
        _ => return None,
    };
    Some(Expr::Assign {
        op,
        lhs: Box::new(extract_expr(&lhs, ctx)?),
        rhs: Box::new(extract_expr(&rhs, ctx)?),
        line,
    })
}

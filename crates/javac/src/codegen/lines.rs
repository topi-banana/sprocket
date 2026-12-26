use super::*;

pub(crate) fn first_line(statement: &Stmt) -> u32 {
    match statement {
        Stmt::Expr { line, .. } => *line,
        _ => 0,
    }
}

pub(crate) fn statement_line(statement: &Stmt) -> u32 {
    match statement {
        Stmt::Block(block) => block
            .statements
            .first()
            .map_or(block.closing_line, statement_line),
        Stmt::LocalVar { line, .. }
        | Stmt::Expr { line, .. }
        | Stmt::Return { line, .. }
        | Stmt::If { line, .. }
        | Stmt::While { line, .. }
        | Stmt::DoWhile { line, .. }
        | Stmt::For { line, .. }
        | Stmt::EnhancedFor { line, .. }
        | Stmt::Break { line }
        | Stmt::Continue { line }
        | Stmt::Throw { line, .. }
        | Stmt::Try { line, .. }
        | Stmt::Switch { line, .. }
        | Stmt::Assert { line, .. } => *line,
        Stmt::Empty(line) => *line,
    }
}

pub(crate) fn block_first_line(block: &Block) -> u32 {
    block
        .statements
        .first()
        .map_or(block.closing_line, statement_line)
}

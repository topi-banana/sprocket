use super::*;

impl<'a> MethodGen<'a> {
    pub(crate) fn emit_block(&mut self, block: &Block) {
        self.push_scope();
        let scope_index = self.scopes.len() - 1;
        self.emit_block_contents(block);
        // javac's internalVisitBlock sets the pending position to the closing
        // brace and then closes locals; closing a local calls curCP() which
        // flushes the pending line marker while the code is still alive.
        let has_scope_local = self.scopes[scope_index]
            .iter()
            .any(|&index| !self.locals[index].is_constant);
        if has_scope_local && self.reachable && block.closing_line != 0 {
            self.set_line(block.closing_line);
            self.flush_line();
        }
        self.pop_scope();
    }
    pub(crate) fn emit_block_contents(&mut self, block: &Block) {
        self.emit_statements_no_scope(&block.statements);
    }
    pub(crate) fn emit_statements_no_scope(&mut self, statements: &[Stmt]) {
        for statement in statements {
            if !self.reachable {
                break;
            }
            self.emit_stmt(statement);
        }
    }
}

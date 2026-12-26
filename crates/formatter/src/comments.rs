use sprocket_cst::SyntaxKind;

use crate::output::Formatter;

impl Formatter<'_> {
    pub(super) fn format_line_comment(&mut self, text: &str) {
        if !self.line_start {
            self.space();
        }
        self.write(text);
        self.ensure_newline();
        self.prev_kind = Some(SyntaxKind::LineComment);
        self.prev_was_value = false;
        self.prev_was_unary = false;
    }

    pub(super) fn format_block_comment(&mut self, text: &str) {
        if !self.line_start
            && !matches!(
                self.prev_kind,
                None | Some(SyntaxKind::LParen | SyntaxKind::LBracket | SyntaxKind::LBrace)
            )
        {
            self.space();
        }
        self.write(text);
        if text.contains('\n') {
            self.line_start = true;
        } else {
            self.space();
        }
        self.prev_kind = Some(SyntaxKind::BlockComment);
        self.prev_was_value = false;
        self.prev_was_unary = false;
    }
}

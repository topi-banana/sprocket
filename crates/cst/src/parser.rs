use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::lexer::{LexToken, lex};
use crate::{SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken, TextRange};

/// A syntax error recovered by the parser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxError {
    pub message: String,
    pub range: TextRange,
}

impl SyntaxError {
    #[must_use]
    pub fn new(message: impl Into<String>, range: TextRange) -> Self {
        Self {
            message: message.into(),
            range,
        }
    }
}

/// Result of parsing a Java source file into a lossless concrete syntax tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parse {
    root: SyntaxNode,
    errors: Vec<SyntaxError>,
}

impl Parse {
    #[must_use]
    pub const fn root(&self) -> &SyntaxNode {
        &self.root
    }

    #[must_use]
    pub fn syntax(&self) -> SyntaxNode {
        self.root.clone()
    }

    #[must_use]
    pub fn into_syntax(self) -> SyntaxNode {
        self.root
    }

    #[must_use]
    pub fn errors(&self) -> &[SyntaxError] {
        &self.errors
    }

    #[must_use]
    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }

    #[must_use]
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }
}

/// Parse Java source into a lossless CST.
#[must_use]
pub fn parse(src: &str) -> Parse {
    let tokens = lex(src);
    let mut parser = Parser {
        src,
        tokens,
        pos: 0,
        frames: Vec::new(),
        root: None,
        errors: Vec::new(),
    };
    parser.start_node(SyntaxKind::CompilationUnit);
    parser.parse_compilation_unit();
    while !parser.at_eof() {
        parser.error_bump("unexpected token");
    }
    parser.drain_trivia();
    parser.finish_node();
    let root = parser.root.unwrap_or_else(|| {
        SyntaxNode::new(
            SyntaxKind::CompilationUnit,
            Vec::new(),
            TextRange::new(0, src.len()),
        )
    });
    Parse {
        root,
        errors: parser.errors,
    }
}

struct Frame {
    kind: SyntaxKind,
    start: usize,
    children: Vec<SyntaxElement>,
}

struct Parser<'a> {
    src: &'a str,
    tokens: Vec<LexToken>,
    pos: usize,
    frames: Vec<Frame>,
    root: Option<SyntaxNode>,
    errors: Vec<SyntaxError>,
}

impl<'a> Parser<'a> {
    // ------------------------------------------------------------------
    // Token and tree helpers
    // ------------------------------------------------------------------

    fn skip_trivia_from(&self, mut idx: usize) -> usize {
        while idx < self.tokens.len() && self.tokens[idx].kind.is_trivia() {
            idx += 1;
        }
        idx
    }

    fn sig_index(&self, n: usize) -> Option<usize> {
        let mut idx = self.skip_trivia_from(self.pos);
        if idx >= self.tokens.len() {
            return None;
        }
        for _ in 0..n {
            idx = self.skip_trivia_from(idx + 1);
            if idx >= self.tokens.len() {
                return None;
            }
        }
        Some(idx)
    }

    fn peek_kind(&self) -> Option<SyntaxKind> {
        self.sig_index(0).map(|idx| self.tokens[idx].kind)
    }

    fn nth_sig_kind(&self, n: usize) -> Option<SyntaxKind> {
        self.sig_index(n).map(|idx| self.tokens[idx].kind)
    }

    fn at(&self, kind: SyntaxKind) -> bool {
        self.peek_kind() == Some(kind)
    }

    fn at_eof(&self) -> bool {
        self.peek_kind().is_none()
    }

    fn current_offset(&self) -> usize {
        self.sig_index(0)
            .map_or(self.src.len(), |idx| self.tokens[idx].start)
    }

    fn current_range(&self) -> TextRange {
        if let Some(idx) = self.sig_index(0) {
            TextRange::new(self.tokens[idx].start, self.tokens[idx].end)
        } else {
            TextRange::new(self.src.len(), self.src.len())
        }
    }

    fn kind_at_raw(&self, idx: usize) -> Option<SyntaxKind> {
        let idx = self.skip_trivia_from(idx);
        (idx < self.tokens.len()).then(|| self.tokens[idx].kind)
    }

    fn sig_after(&self, idx: usize) -> usize {
        self.skip_trivia_from(idx + 1)
    }

    fn kind_after(&self, idx: usize) -> Option<SyntaxKind> {
        let after = self.sig_after(idx);
        (after < self.tokens.len()).then(|| self.tokens[after].kind)
    }

    fn drain_trivia(&mut self) {
        if self.frames.is_empty() {
            return;
        }
        while self.pos < self.tokens.len() && self.tokens[self.pos].kind.is_trivia() {
            let token = self.tokens[self.pos];
            self.pos += 1;
            let text = self.src[token.start..token.end].into();
            let node = SyntaxToken::new(token.kind, text, TextRange::new(token.start, token.end));
            if let Some(frame) = self.frames.last_mut() {
                frame.children.push(SyntaxElement::Token(node));
            }
        }
    }

    fn bump(&mut self) -> Option<SyntaxKind> {
        self.drain_trivia();
        if self.pos >= self.tokens.len() {
            return None;
        }
        let token = self.tokens[self.pos];
        self.pos += 1;
        let text = self.src[token.start..token.end].into();
        let syntax_token =
            SyntaxToken::new(token.kind, text, TextRange::new(token.start, token.end));
        if let Some(frame) = self.frames.last_mut() {
            frame.children.push(SyntaxElement::Token(syntax_token));
        }
        Some(token.kind)
    }

    fn start_node(&mut self, kind: SyntaxKind) {
        self.drain_trivia();
        let start = self.current_offset();
        self.frames.push(Frame {
            kind,
            start,
            children: Vec::new(),
        });
    }

    fn start_node_with_children(&mut self, kind: SyntaxKind, children: Vec<SyntaxElement>) {
        let start = children
            .first()
            .map_or_else(|| self.current_offset(), |child| child.range().start());
        self.frames.push(Frame {
            kind,
            start,
            children,
        });
    }

    fn finish_node(&mut self) {
        let Some(frame) = self.frames.pop() else {
            return;
        };
        let end = frame
            .children
            .last()
            .map_or(frame.start, |child| child.range().end());
        let node = SyntaxNode::new(frame.kind, frame.children, TextRange::new(frame.start, end));
        if let Some(parent) = self.frames.last_mut() {
            parent.children.push(SyntaxElement::Node(node));
        } else {
            self.root = Some(node);
        }
    }

    fn node(&mut self, kind: SyntaxKind, parse: impl FnOnce(&mut Self)) {
        self.start_node(kind);
        parse(self);
        self.finish_node();
    }

    fn children_len(&self) -> usize {
        self.frames.last().map_or(0, |frame| frame.children.len())
    }

    fn take_children_from(&mut self, index: usize) -> Vec<SyntaxElement> {
        self.frames
            .last_mut()
            .map_or_else(Vec::new, |frame| frame.children.split_off(index))
    }

    fn make_node(&self, kind: SyntaxKind, children: Vec<SyntaxElement>) -> SyntaxNode {
        let start = children
            .first()
            .map_or_else(|| self.current_offset(), |child| child.range().start());
        let end = children.last().map_or(start, |child| child.range().end());
        SyntaxNode::new(kind, children, TextRange::new(start, end))
    }

    fn error(&mut self, message: impl Into<String>) {
        let range = self.current_range();
        self.errors.push(SyntaxError::new(message, range));
    }

    fn error_bump(&mut self, message: impl Into<String>) {
        self.start_node(SyntaxKind::Error);
        self.error(message);
        if self.peek_kind().is_some() {
            self.bump();
        }
        self.finish_node();
    }

    fn expect(&mut self, kind: SyntaxKind) -> bool {
        if self.at(kind) {
            self.bump();
            true
        } else {
            self.error(format!("expected {:?}", kind));
            false
        }
    }

    fn expect_ident(&mut self) -> bool {
        if self.at(SyntaxKind::Ident) {
            self.bump();
            true
        } else {
            self.error("expected identifier");
            false
        }
    }

    fn expect_gt(&mut self) -> bool {
        self.drain_trivia();
        if self.pos >= self.tokens.len() {
            self.error("expected `>`");
            return false;
        }
        let token = self.tokens[self.pos];
        match token.kind {
            SyntaxKind::Gt => {
                self.bump();
                true
            }
            SyntaxKind::Shr | SyntaxKind::ShrEq | SyntaxKind::Ushr | SyntaxKind::UshrEq => {
                let text = &self.src[token.start..token.end];
                let first_end = token.start + 1;
                let rest = &text[1..];
                let rest_kind = match rest {
                    ">" => SyntaxKind::Gt,
                    ">=" => SyntaxKind::GtEq,
                    ">>" => SyntaxKind::Shr,
                    ">>=" => SyntaxKind::ShrEq,
                    _ => SyntaxKind::Invalid,
                };
                self.tokens[self.pos] = LexToken {
                    kind: SyntaxKind::Gt,
                    start: token.start,
                    end: first_end,
                };
                self.tokens.insert(
                    self.pos + 1,
                    LexToken {
                        kind: rest_kind,
                        start: first_end,
                        end: token.end,
                    },
                );
                self.bump();
                true
            }
            _ => {
                self.error("expected `>`");
                false
            }
        }
    }

    // ------------------------------------------------------------------
    // Lookahead helpers
    // ------------------------------------------------------------------

    fn is_modifier_keyword(kind: SyntaxKind) -> bool {
        matches!(
            kind,
            SyntaxKind::KwPublic
                | SyntaxKind::KwProtected
                | SyntaxKind::KwPrivate
                | SyntaxKind::KwStatic
                | SyntaxKind::KwFinal
                | SyntaxKind::KwAbstract
                | SyntaxKind::KwNative
                | SyntaxKind::KwSynchronized
                | SyntaxKind::KwTransient
                | SyntaxKind::KwVolatile
                | SyntaxKind::KwStrictfp
                | SyntaxKind::KwDefault
                | SyntaxKind::KwSealed
        )
    }

    fn skip_annotation_from(&self, at: usize) -> usize {
        let mut idx = self.sig_after(at);
        if self.kind_at_raw(idx) == Some(SyntaxKind::Ident) {
            idx = self.scan_qualified_end(idx);
        }
        if self.kind_at_raw(idx) == Some(SyntaxKind::LParen) {
            idx = self.skip_balanced_from(idx, SyntaxKind::LParen, SyntaxKind::RParen);
        }
        idx
    }

    fn skip_modifiers_from(&self, mut idx: usize) -> usize {
        let mut guard = 0;
        loop {
            guard += 1;
            if guard > 1000 {
                return idx;
            }
            let Some(kind) = self.kind_at_raw(idx) else {
                return idx;
            };
            if Self::is_modifier_keyword(kind) {
                idx = self.sig_after(idx);
            } else if kind == SyntaxKind::At {
                let next = self.kind_after(idx);
                if next == Some(SyntaxKind::KwInterface) {
                    return self.skip_trivia_from(idx);
                }
                idx = self.skip_annotation_from(idx);
            } else {
                return self.skip_trivia_from(idx);
            }
        }
    }

    fn skip_balanced_from(&self, open_idx: usize, open: SyntaxKind, close: SyntaxKind) -> usize {
        let mut depth = 0usize;
        let mut idx = open_idx;
        let mut guard = 0;
        loop {
            guard += 1;
            if guard > 100_000 || idx >= self.tokens.len() {
                return self.tokens.len();
            }
            match self.kind_at_raw(idx) {
                Some(kind) if kind == open => depth += 1,
                Some(kind) if kind == close => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return self.sig_after(idx);
                    }
                }
                None => return self.tokens.len(),
                _ => {}
            }
            idx = self.sig_after(idx);
        }
    }

    fn scan_qualified_end(&self, idx: usize) -> usize {
        if self.kind_at_raw(idx) != Some(SyntaxKind::Ident) {
            return self.skip_trivia_from(idx);
        }
        let mut current = idx;
        loop {
            let dot = self.sig_after(current);
            if self.kind_at_raw(dot) == Some(SyntaxKind::Dot)
                && self.kind_after(dot) == Some(SyntaxKind::Ident)
            {
                current = self.sig_after(dot);
            } else {
                return self.sig_after(current);
            }
        }
    }

    fn scan_angles_end(&self, open_idx: usize) -> usize {
        let mut depth = 0usize;
        let mut idx = open_idx;
        let mut guard = 0;
        loop {
            guard += 1;
            if guard > 100_000 || idx >= self.tokens.len() {
                return self.tokens.len();
            }
            match self.kind_at_raw(idx) {
                Some(SyntaxKind::Lt) => depth += 1,
                Some(SyntaxKind::Gt) => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return self.sig_after(idx);
                    }
                }
                Some(SyntaxKind::Shr) => {
                    depth = depth.saturating_sub(2);
                    if depth == 0 {
                        return self.sig_after(idx);
                    }
                }
                Some(SyntaxKind::Ushr) => {
                    depth = depth.saturating_sub(3);
                    if depth == 0 {
                        return self.sig_after(idx);
                    }
                }
                Some(SyntaxKind::ShrEq) | Some(SyntaxKind::UshrEq) => {
                    depth = depth.saturating_sub(2);
                    if depth == 0 {
                        return self.sig_after(idx);
                    }
                }
                Some(SyntaxKind::Semi | SyntaxKind::LBrace | SyntaxKind::RParen) => {
                    return self.skip_trivia_from(idx);
                }
                None => return self.tokens.len(),
                _ => {}
            }
            idx = self.sig_after(idx);
        }
    }

    fn scan_base_type_end(&self, idx: usize) -> Option<usize> {
        let idx = self.skip_trivia_from(idx);
        let kind = self.kind_at_raw(idx)?;
        let mut end = match kind {
            SyntaxKind::KwByte
            | SyntaxKind::KwShort
            | SyntaxKind::KwInt
            | SyntaxKind::KwLong
            | SyntaxKind::KwChar
            | SyntaxKind::KwFloat
            | SyntaxKind::KwDouble
            | SyntaxKind::KwBoolean
            | SyntaxKind::KwVoid => self.sig_after(idx),
            SyntaxKind::Ident => {
                let mut end = self.scan_qualified_end(idx);
                if self.kind_at_raw(end) == Some(SyntaxKind::Lt) {
                    end = self.scan_angles_end(end);
                }
                end
            }
            _ => return None,
        };
        end = self.skip_trivia_from(end);
        Some(end)
    }

    fn scan_type_end(&self, idx: usize) -> Option<usize> {
        let mut end = self.scan_base_type_end(idx)?;
        loop {
            if self.kind_at_raw(end) == Some(SyntaxKind::LBracket)
                && self.kind_after(end) == Some(SyntaxKind::RBracket)
            {
                end = self.sig_after(self.sig_after(end));
            } else {
                return Some(self.skip_trivia_from(end));
            }
        }
    }

    fn type_decl_kind_at(&self, idx: usize) -> Option<SyntaxKind> {
        let idx = self.skip_modifiers_from(idx);
        match self.kind_at_raw(idx)? {
            SyntaxKind::KwClass => Some(SyntaxKind::ClassDecl),
            SyntaxKind::KwInterface => Some(SyntaxKind::InterfaceDecl),
            SyntaxKind::KwEnum => Some(SyntaxKind::EnumDecl),
            SyntaxKind::KwRecord => Some(SyntaxKind::RecordDecl),
            SyntaxKind::At if self.kind_after(idx) == Some(SyntaxKind::KwInterface) => {
                Some(SyntaxKind::AnnotationTypeDecl)
            }
            _ => None,
        }
    }

    fn type_decl_kind_ahead(&self) -> Option<SyntaxKind> {
        self.type_decl_kind_at(self.pos)
    }

    fn member_kind_ahead(&self) -> Option<SyntaxKind> {
        let idx = self.skip_trivia_from(self.pos);
        let kind = self.kind_at_raw(idx)?;
        if kind == SyntaxKind::KwStatic && self.kind_after(idx) == Some(SyntaxKind::LBrace) {
            return Some(SyntaxKind::InitializerBlock);
        }
        if kind == SyntaxKind::LBrace {
            return Some(SyntaxKind::InitializerBlock);
        }
        let idx = self.skip_modifiers_from(idx);
        let kind = self.kind_at_raw(idx)?;
        if kind == SyntaxKind::Semi {
            return Some(SyntaxKind::EmptyDecl);
        }
        if matches!(
            kind,
            SyntaxKind::KwClass
                | SyntaxKind::KwInterface
                | SyntaxKind::KwEnum
                | SyntaxKind::KwRecord
        ) || (kind == SyntaxKind::At && self.kind_after(idx) == Some(SyntaxKind::KwInterface))
        {
            return Some(SyntaxKind::TypeDecl);
        }
        if kind == SyntaxKind::Lt {
            let after_params = self.scan_angles_end(idx);
            if self.kind_at_raw(after_params) == Some(SyntaxKind::Ident)
                && self.kind_after(after_params) == Some(SyntaxKind::LParen)
            {
                return Some(SyntaxKind::ConstructorDecl);
            }
            if let Some(after_type) = self.scan_type_end(after_params)
                && self.kind_at_raw(after_type) == Some(SyntaxKind::Ident)
                && self.kind_after(after_type) == Some(SyntaxKind::LParen)
            {
                return Some(SyntaxKind::MethodDecl);
            }
            return Some(SyntaxKind::FieldDecl);
        }
        if kind == SyntaxKind::Ident && self.kind_after(idx) == Some(SyntaxKind::LParen) {
            return Some(SyntaxKind::ConstructorDecl);
        }
        if let Some(after_type) = self.scan_type_end(idx) {
            if self.kind_at_raw(after_type) == Some(SyntaxKind::Ident)
                && self.kind_after(after_type) == Some(SyntaxKind::LParen)
            {
                return Some(SyntaxKind::MethodDecl);
            }
            return Some(SyntaxKind::FieldDecl);
        }
        None
    }

    fn looks_like_local_var_decl(&self) -> bool {
        let idx = self.skip_modifiers_from(self.pos);
        let Some(after_type) = self.scan_type_end(idx) else {
            return false;
        };
        if self.kind_at_raw(after_type) != Some(SyntaxKind::Ident) {
            return false;
        }
        let mut after_name = self.sig_after(after_type);
        while self.kind_at_raw(after_name) == Some(SyntaxKind::LBracket)
            && self.kind_after(after_name) == Some(SyntaxKind::RBracket)
        {
            after_name = self.sig_after(self.sig_after(after_name));
        }
        matches!(
            self.kind_at_raw(after_name),
            Some(
                SyntaxKind::Eq
                    | SyntaxKind::Semi
                    | SyntaxKind::Comma
                    | SyntaxKind::Colon
                    | SyntaxKind::RParen
            )
        )
    }

    fn for_is_enhanced(&self) -> bool {
        let Some(for_idx) = self.sig_index(0) else {
            return false;
        };
        let paren = self.sig_after(for_idx);
        if self.kind_at_raw(paren) != Some(SyntaxKind::LParen) {
            return false;
        }
        let mut depth = 0usize;
        let mut idx = paren;
        let mut guard = 0;
        loop {
            guard += 1;
            if guard > 10_000 {
                return false;
            }
            match self.kind_at_raw(idx) {
                Some(SyntaxKind::LParen) | Some(SyntaxKind::LBracket) => depth += 1,
                Some(SyntaxKind::RParen) | Some(SyntaxKind::RBracket) => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return false;
                    }
                }
                Some(SyntaxKind::Semi) if depth == 1 => return false,
                Some(SyntaxKind::Colon) if depth == 1 => return true,
                None => return false,
                _ => {}
            }
            idx = self.sig_after(idx);
        }
    }

    fn looks_like_class_literal(&self) -> bool {
        let Some(after_type) = self.scan_type_end(self.pos) else {
            return false;
        };
        if self.kind_at_raw(after_type) != Some(SyntaxKind::Dot) {
            return false;
        }
        self.kind_after(after_type) == Some(SyntaxKind::KwClass)
    }

    fn looks_like_cast(&self) -> bool {
        let Some(lparen) = self.sig_index(0) else {
            return false;
        };
        if self.tokens[lparen].kind != SyntaxKind::LParen {
            return false;
        }
        let inside = self.sig_after(lparen);
        let inside_kind = self.kind_at_raw(inside);
        let is_primitive = matches!(
            inside_kind,
            Some(
                SyntaxKind::KwByte
                    | SyntaxKind::KwShort
                    | SyntaxKind::KwInt
                    | SyntaxKind::KwLong
                    | SyntaxKind::KwChar
                    | SyntaxKind::KwFloat
                    | SyntaxKind::KwDouble
                    | SyntaxKind::KwBoolean
            )
        );
        let Some(mut after_type) = self.scan_type_end(inside) else {
            return false;
        };
        while self.kind_at_raw(after_type) == Some(SyntaxKind::Amp) {
            let next = self.sig_after(after_type);
            let Some(next_end) = self.scan_type_end(next) else {
                return false;
            };
            after_type = next_end;
        }
        if self.kind_at_raw(after_type) != Some(SyntaxKind::RParen) {
            return false;
        }
        if is_primitive {
            return true;
        }
        let next = self.kind_after(after_type);
        matches!(
            next,
            Some(
                SyntaxKind::Ident
                    | SyntaxKind::LParen
                    | SyntaxKind::KwNew
                    | SyntaxKind::KwThis
                    | SyntaxKind::KwSuper
                    | SyntaxKind::KwTrue
                    | SyntaxKind::KwFalse
                    | SyntaxKind::KwNull
                    | SyntaxKind::Bang
                    | SyntaxKind::Tilde
                    | SyntaxKind::PlusPlus
                    | SyntaxKind::MinusMinus
                    | SyntaxKind::IntLiteral
                    | SyntaxKind::LongLiteral
                    | SyntaxKind::FloatLiteral
                    | SyntaxKind::DoubleLiteral
                    | SyntaxKind::CharLiteral
                    | SyntaxKind::StringLiteral
            )
        )
    }

    fn looks_like_lambda(&self) -> bool {
        let Some(open) = self.sig_index(0) else {
            return false;
        };
        if self.tokens[open].kind != SyntaxKind::LParen {
            return false;
        }
        let mut depth = 0usize;
        let mut idx = open;
        let mut guard = 0;
        loop {
            guard += 1;
            if guard > 10_000 {
                return false;
            }
            match self.kind_at_raw(idx) {
                Some(SyntaxKind::LParen) => depth += 1,
                Some(SyntaxKind::RParen) => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return self.kind_after(idx) == Some(SyntaxKind::Arrow);
                    }
                }
                None => return false,
                _ => {}
            }
            idx = self.sig_after(idx);
        }
    }

    // ------------------------------------------------------------------
    // Compilation unit
    // ------------------------------------------------------------------

    fn parse_compilation_unit(&mut self) {
        // Package annotations appear before the package declaration.
        while self.at(SyntaxKind::At) {
            let idx = self.skip_modifiers_from(self.pos);
            if self.kind_at_raw(idx) == Some(SyntaxKind::KwPackage) {
                self.parse_annotation();
            } else {
                break;
            }
        }
        if self.at(SyntaxKind::KwPackage) {
            self.parse_package_decl();
        }
        while self.at(SyntaxKind::KwImport) {
            let before = self.pos;
            self.parse_import_decl();
            if self.pos == before {
                self.error_bump("invalid import declaration");
            }
        }
        while !self.at_eof() {
            let before = self.pos;
            if self.at(SyntaxKind::Semi) {
                self.bump();
                continue;
            }
            if self.type_decl_kind_ahead().is_some() {
                self.parse_type_decl();
            } else {
                self.error_bump("expected type declaration");
            }
            if self.pos == before {
                self.error_bump("unexpected token");
            }
        }
    }

    fn parse_package_decl(&mut self) {
        self.node(SyntaxKind::PackageDecl, |p| {
            p.expect(SyntaxKind::KwPackage);
            p.parse_qualified_name();
            p.expect(SyntaxKind::Semi);
        });
    }

    fn parse_import_decl(&mut self) {
        self.node(SyntaxKind::ImportDecl, |p| {
            p.expect(SyntaxKind::KwImport);
            if p.at(SyntaxKind::KwStatic) {
                p.bump();
            }
            p.node(SyntaxKind::ImportPath, |p| {
                p.parse_qualified_name();
                if p.at(SyntaxKind::Dot) && p.nth_sig_kind(1) == Some(SyntaxKind::Star) {
                    p.bump();
                    p.bump();
                }
            });
            p.expect(SyntaxKind::Semi);
        });
    }

    fn parse_qualified_name(&mut self) {
        self.node(SyntaxKind::QualifiedName, |p| {
            p.expect_ident();
            while p.at(SyntaxKind::Dot) && p.nth_sig_kind(1) == Some(SyntaxKind::Ident) {
                p.bump();
                p.bump();
            }
        });
    }

    // ------------------------------------------------------------------
    // Declarations
    // ------------------------------------------------------------------

    fn parse_type_decl(&mut self) {
        self.start_node(SyntaxKind::TypeDecl);
        match self.type_decl_kind_ahead() {
            Some(SyntaxKind::ClassDecl) => self.parse_class_decl(),
            Some(SyntaxKind::InterfaceDecl) => self.parse_interface_decl(),
            Some(SyntaxKind::EnumDecl) => self.parse_enum_decl(),
            Some(SyntaxKind::RecordDecl) => self.parse_record_decl(),
            Some(SyntaxKind::AnnotationTypeDecl) => self.parse_annotation_type_decl(),
            _ => self.error_bump("expected type declaration"),
        }
        self.finish_node();
    }

    fn parse_modifiers(&mut self) {
        loop {
            if self.at(SyntaxKind::At) && self.nth_sig_kind(1) != Some(SyntaxKind::KwInterface) {
                self.node(SyntaxKind::Modifier, |p| p.parse_annotation());
            } else if let Some(kind) = self.peek_kind()
                && Self::is_modifier_keyword(kind)
            {
                self.node(SyntaxKind::Modifier, |p| {
                    p.bump();
                });
            } else {
                break;
            }
        }
    }

    fn parse_annotation(&mut self) {
        self.node(SyntaxKind::Annotation, |p| {
            p.expect(SyntaxKind::At);
            p.parse_qualified_name();
            if p.at(SyntaxKind::LParen) {
                p.node(SyntaxKind::AnnotationArgs, |p| {
                    p.bump();
                    if !p.at(SyntaxKind::RParen) {
                        p.node(SyntaxKind::AnnotationValueList, |p| {
                            loop {
                                p.node(SyntaxKind::AnnotationValue, |p| {
                                    if p.at(SyntaxKind::Ident)
                                        && p.nth_sig_kind(1) == Some(SyntaxKind::Eq)
                                    {
                                        p.bump();
                                        p.bump();
                                    }
                                    if p.at(SyntaxKind::At) {
                                        p.parse_annotation();
                                    } else if p.at(SyntaxKind::LBrace) {
                                        p.parse_array_init();
                                    } else {
                                        p.parse_expr();
                                    }
                                });
                                if p.at(SyntaxKind::Comma) {
                                    p.bump();
                                } else {
                                    break;
                                }
                            }
                        });
                    }
                    p.expect(SyntaxKind::RParen);
                });
            }
        });
    }

    fn parse_class_decl(&mut self) {
        self.node(SyntaxKind::ClassDecl, |p| {
            p.parse_modifiers();
            p.expect(SyntaxKind::KwClass);
            p.expect_ident();
            if p.at(SyntaxKind::Lt) {
                p.parse_type_params();
            }
            if p.at(SyntaxKind::KwExtends) {
                p.node(SyntaxKind::ExtendsClause, |p| {
                    p.bump();
                    p.parse_type_ref();
                });
            }
            if p.at(SyntaxKind::KwImplements) {
                p.node(SyntaxKind::ImplementsClause, |p| {
                    p.bump();
                    p.parse_type_list();
                });
            }
            if p.at(SyntaxKind::KwPermits) {
                p.node(SyntaxKind::PermitsClause, |p| {
                    p.bump();
                    p.parse_type_list();
                });
            }
            p.parse_class_body();
        });
    }

    fn parse_interface_decl(&mut self) {
        self.node(SyntaxKind::InterfaceDecl, |p| {
            p.parse_modifiers();
            p.expect(SyntaxKind::KwInterface);
            p.expect_ident();
            if p.at(SyntaxKind::Lt) {
                p.parse_type_params();
            }
            if p.at(SyntaxKind::KwExtends) {
                p.node(SyntaxKind::ExtendsClause, |p| {
                    p.bump();
                    p.parse_type_ref();
                    while p.at(SyntaxKind::Comma) {
                        p.bump();
                        p.parse_type_ref();
                    }
                });
            }
            if p.at(SyntaxKind::KwPermits) {
                p.node(SyntaxKind::PermitsClause, |p| {
                    p.bump();
                    p.parse_type_list();
                });
            }
            p.parse_class_body();
        });
    }

    fn parse_enum_decl(&mut self) {
        self.node(SyntaxKind::EnumDecl, |p| {
            p.parse_modifiers();
            p.expect(SyntaxKind::KwEnum);
            p.expect_ident();
            if p.at(SyntaxKind::KwImplements) {
                p.node(SyntaxKind::ImplementsClause, |p| {
                    p.bump();
                    p.parse_type_list();
                });
            }
            p.node(SyntaxKind::EnumBody, |p| {
                p.expect(SyntaxKind::LBrace);
                if !p.at(SyntaxKind::RBrace) && !p.at(SyntaxKind::Semi) {
                    p.node(SyntaxKind::EnumConstantList, |p| {
                        loop {
                            p.parse_enum_constant();
                            if p.at(SyntaxKind::Comma) {
                                p.bump();
                                if p.at(SyntaxKind::RBrace) || p.at(SyntaxKind::Semi) {
                                    break;
                                }
                            } else {
                                break;
                            }
                        }
                    });
                }
                if p.at(SyntaxKind::Semi) {
                    p.bump();
                }
                while !p.at(SyntaxKind::RBrace) && !p.at_eof() {
                    let before = p.pos;
                    p.parse_member();
                    if p.pos == before {
                        p.error_bump("unexpected token in enum body");
                    }
                }
                p.expect(SyntaxKind::RBrace);
            });
        });
    }

    fn parse_enum_constant(&mut self) {
        self.node(SyntaxKind::EnumConstant, |p| {
            p.parse_modifiers();
            p.expect_ident();
            if p.at(SyntaxKind::LParen) {
                p.parse_arg_list();
            }
            if p.at(SyntaxKind::LBrace) {
                p.parse_class_body();
            }
        });
    }

    fn parse_record_decl(&mut self) {
        self.node(SyntaxKind::RecordDecl, |p| {
            p.parse_modifiers();
            p.expect(SyntaxKind::KwRecord);
            p.expect_ident();
            if p.at(SyntaxKind::Lt) {
                p.parse_type_params();
            }
            p.parse_param_list();
            if p.at(SyntaxKind::KwImplements) {
                p.node(SyntaxKind::ImplementsClause, |p| {
                    p.bump();
                    p.parse_type_list();
                });
            }
            p.parse_class_body();
        });
    }

    fn parse_annotation_type_decl(&mut self) {
        self.node(SyntaxKind::AnnotationTypeDecl, |p| {
            p.parse_modifiers();
            p.expect(SyntaxKind::At);
            p.expect(SyntaxKind::KwInterface);
            p.expect_ident();
            p.parse_class_body();
        });
    }

    fn parse_class_body(&mut self) {
        self.node(SyntaxKind::ClassBody, |p| {
            p.expect(SyntaxKind::LBrace);
            while !p.at(SyntaxKind::RBrace) && !p.at_eof() {
                let before = p.pos;
                p.parse_member();
                if p.pos == before {
                    p.error_bump("unexpected token in class body");
                }
            }
            p.expect(SyntaxKind::RBrace);
        });
    }

    fn parse_member(&mut self) {
        self.start_node(SyntaxKind::Member);
        match self.member_kind_ahead() {
            Some(SyntaxKind::FieldDecl) => self.parse_field_decl(),
            Some(SyntaxKind::MethodDecl) => self.parse_method_decl(),
            Some(SyntaxKind::ConstructorDecl) => self.parse_constructor_decl(),
            Some(SyntaxKind::InitializerBlock) => self.parse_initializer_block(),
            Some(SyntaxKind::TypeDecl) => self.parse_type_decl(),
            Some(SyntaxKind::EmptyDecl) => self.node(SyntaxKind::EmptyDecl, |p| {
                p.expect(SyntaxKind::Semi);
            }),
            _ => self.error_bump("expected class member"),
        }
        self.finish_node();
    }

    fn parse_field_decl(&mut self) {
        self.node(SyntaxKind::FieldDecl, |p| {
            p.parse_modifiers();
            p.parse_type_ref();
            p.parse_var_decl_list();
            p.expect(SyntaxKind::Semi);
        });
    }

    fn parse_method_decl(&mut self) {
        self.node(SyntaxKind::MethodDecl, |p| {
            p.parse_modifiers();
            if p.at(SyntaxKind::Lt) {
                p.parse_type_params();
            }
            p.parse_type_ref();
            p.expect_ident();
            p.parse_param_list();
            if p.at(SyntaxKind::KwThrows) {
                p.parse_throws_clause();
            }
            if p.at(SyntaxKind::KwDefault) {
                p.bump();
                if p.at(SyntaxKind::At) {
                    p.parse_annotation();
                } else {
                    p.parse_expr();
                }
            }
            if p.at(SyntaxKind::LBrace) {
                p.parse_block();
            } else {
                p.expect(SyntaxKind::Semi);
            }
        });
    }

    fn parse_constructor_decl(&mut self) {
        self.node(SyntaxKind::ConstructorDecl, |p| {
            p.parse_modifiers();
            if p.at(SyntaxKind::Lt) {
                p.parse_type_params();
            }
            p.expect_ident();
            p.parse_param_list();
            if p.at(SyntaxKind::KwThrows) {
                p.parse_throws_clause();
            }
            p.parse_block();
        });
    }

    fn parse_initializer_block(&mut self) {
        self.node(SyntaxKind::InitializerBlock, |p| {
            if p.at(SyntaxKind::KwStatic) {
                p.bump();
            }
            p.parse_block();
        });
    }

    fn parse_var_decl_list(&mut self) {
        self.node(SyntaxKind::VarDeclList, |p| {
            loop {
                p.node(SyntaxKind::VarDeclarator, |p| {
                    p.expect_ident();
                    p.parse_trailing_array_dims();
                    if p.at(SyntaxKind::Eq) {
                        p.bump();
                        p.parse_expr();
                    }
                });
                if p.at(SyntaxKind::Comma) {
                    p.bump();
                } else {
                    break;
                }
            }
        });
    }

    fn parse_trailing_array_dims(&mut self) {
        loop {
            while self.at(SyntaxKind::At) {
                let next = self.nth_sig_kind(1);
                if next == Some(SyntaxKind::KwInterface) {
                    return;
                }
                self.parse_annotation();
            }
            if self.at(SyntaxKind::LBracket) && self.nth_sig_kind(1) == Some(SyntaxKind::RBracket) {
                self.bump();
                self.bump();
            } else {
                break;
            }
        }
    }

    fn parse_param_list(&mut self) {
        self.node(SyntaxKind::ParamList, |p| {
            p.expect(SyntaxKind::LParen);
            if !p.at(SyntaxKind::RParen) {
                loop {
                    let before = p.pos;
                    p.parse_param();
                    if p.pos == before {
                        p.error_bump("expected parameter");
                    }
                    if p.at(SyntaxKind::Comma) {
                        p.bump();
                    } else {
                        break;
                    }
                }
            }
            p.expect(SyntaxKind::RParen);
        });
    }

    fn parse_param(&mut self) {
        self.node(SyntaxKind::Param, |p| {
            p.parse_modifiers();
            p.parse_type_ref();
            while p.at(SyntaxKind::At) {
                let next = p.nth_sig_kind(1);
                if next == Some(SyntaxKind::KwInterface) {
                    break;
                }
                p.parse_annotation();
            }
            if p.at(SyntaxKind::Ellipsis) {
                p.bump();
            }
            if p.at(SyntaxKind::KwThis) {
                p.bump();
                if p.at(SyntaxKind::Dot) {
                    p.bump();
                    p.expect_ident();
                }
            } else {
                p.expect_ident();
                p.parse_trailing_array_dims();
            }
        });
    }

    fn parse_throws_clause(&mut self) {
        self.node(SyntaxKind::ThrowsClause, |p| {
            p.expect(SyntaxKind::KwThrows);
            p.parse_type_list();
        });
    }

    fn parse_type_list(&mut self) {
        self.node(SyntaxKind::TypeList, |p| {
            loop {
                p.parse_type_ref();
                if p.at(SyntaxKind::Comma) {
                    p.bump();
                } else {
                    break;
                }
            }
        });
    }

    fn parse_type_params(&mut self) {
        self.node(SyntaxKind::TypeParamList, |p| {
            if !p.expect(SyntaxKind::Lt) {
                return;
            }
            loop {
                p.node(SyntaxKind::TypeParam, |p| {
                    while p.at(SyntaxKind::At) {
                        let next = p.nth_sig_kind(1);
                        if next == Some(SyntaxKind::KwInterface) {
                            break;
                        }
                        p.parse_annotation();
                    }
                    p.expect_ident();
                    if p.at(SyntaxKind::KwExtends) {
                        p.bump();
                        p.parse_type_ref();
                        while p.at(SyntaxKind::Amp) {
                            p.bump();
                            p.parse_type_ref();
                        }
                    }
                });
                if p.at(SyntaxKind::Comma) {
                    p.bump();
                } else {
                    break;
                }
            }
            p.expect_gt();
        });
    }

    // ------------------------------------------------------------------
    // Types
    // ------------------------------------------------------------------

    fn parse_type_ref(&mut self) {
        self.start_node(SyntaxKind::TypeRef);
        self.parse_type_ref_inner(true);
        self.finish_node();
    }

    fn parse_base_type_ref(&mut self) {
        self.start_node(SyntaxKind::TypeRef);
        self.parse_type_ref_inner(false);
        self.finish_node();
    }

    fn parse_type_ref_inner(&mut self, allow_arrays: bool) {
        while self.at(SyntaxKind::At) {
            if self.nth_sig_kind(1) == Some(SyntaxKind::KwInterface) {
                break;
            }
            self.parse_annotation();
        }
        match self.peek_kind() {
            Some(
                SyntaxKind::KwByte
                | SyntaxKind::KwShort
                | SyntaxKind::KwInt
                | SyntaxKind::KwLong
                | SyntaxKind::KwChar
                | SyntaxKind::KwFloat
                | SyntaxKind::KwDouble
                | SyntaxKind::KwBoolean,
            ) => self.node(SyntaxKind::PrimitiveType, |p| {
                p.bump();
            }),
            Some(SyntaxKind::KwVoid) => self.node(SyntaxKind::VoidType, |p| {
                p.bump();
            }),
            Some(SyntaxKind::Ident) => self.node(SyntaxKind::NamedType, |p| {
                p.parse_qualified_name();
                if p.at(SyntaxKind::Lt) {
                    p.parse_type_args();
                }
            }),
            _ => self.error_bump("expected type"),
        }
        if allow_arrays {
            loop {
                while self.at(SyntaxKind::At)
                    && self.nth_sig_kind(1) != Some(SyntaxKind::KwInterface)
                {
                    self.parse_annotation();
                }
                if self.at(SyntaxKind::LBracket)
                    && self.nth_sig_kind(1) == Some(SyntaxKind::RBracket)
                {
                    let children = self.take_children_from(0);
                    let element = self.make_node(SyntaxKind::TypeRef, children);
                    self.start_node_with_children(
                        SyntaxKind::ArrayType,
                        vec![SyntaxElement::Node(element)],
                    );
                    self.bump();
                    self.bump();
                    self.finish_node();
                } else {
                    break;
                }
            }
        }
    }

    fn parse_type_args(&mut self) {
        self.node(SyntaxKind::TypeArgs, |p| {
            if !p.expect(SyntaxKind::Lt) {
                return;
            }
            if !p.at(SyntaxKind::Gt) {
                p.node(SyntaxKind::TypeArgList, |p| {
                    loop {
                        p.node(SyntaxKind::TypeArg, |p| {
                            if p.at(SyntaxKind::Question) {
                                p.node(SyntaxKind::WildcardType, |p| {
                                    p.bump();
                                    if p.at(SyntaxKind::KwExtends) || p.at(SyntaxKind::KwSuper) {
                                        p.bump();
                                    }
                                    if p.at(SyntaxKind::Ident)
                                        || p.peek_kind().is_some_and(|kind| {
                                            matches!(
                                                kind,
                                                SyntaxKind::KwByte
                                                    | SyntaxKind::KwShort
                                                    | SyntaxKind::KwInt
                                                    | SyntaxKind::KwLong
                                                    | SyntaxKind::KwChar
                                                    | SyntaxKind::KwFloat
                                                    | SyntaxKind::KwDouble
                                                    | SyntaxKind::KwBoolean
                                            )
                                        })
                                    {
                                        p.parse_type_ref();
                                    }
                                });
                            } else {
                                p.parse_type_ref();
                            }
                        });
                        if p.at(SyntaxKind::Comma) {
                            p.bump();
                        } else {
                            break;
                        }
                    }
                });
            }
            p.expect_gt();
        });
    }

    // ------------------------------------------------------------------
    // Statements
    // ------------------------------------------------------------------

    fn parse_block(&mut self) {
        self.node(SyntaxKind::Block, |p| {
            p.expect(SyntaxKind::LBrace);
            while !p.at(SyntaxKind::RBrace) && !p.at_eof() {
                let before = p.pos;
                p.parse_statement();
                if p.pos == before {
                    p.error_bump("unexpected token in block");
                }
            }
            p.expect(SyntaxKind::RBrace);
        });
    }

    fn parse_statement(&mut self) {
        self.start_node(SyntaxKind::Statement);
        match self.peek_kind() {
            Some(SyntaxKind::LBrace) => self.parse_block(),
            Some(SyntaxKind::Semi) => self.node(SyntaxKind::EmptyStmt, |p| {
                p.bump();
            }),
            Some(SyntaxKind::KwIf) => self.parse_if_stmt(),
            Some(SyntaxKind::KwWhile) => self.parse_while_stmt(),
            Some(SyntaxKind::KwDo) => self.parse_do_while_stmt(),
            Some(SyntaxKind::KwFor) => {
                if self.for_is_enhanced() {
                    self.parse_enhanced_for_stmt();
                } else {
                    self.parse_for_stmt();
                }
            }
            Some(SyntaxKind::KwReturn) => self.parse_return_stmt(),
            Some(SyntaxKind::KwBreak) => self.parse_break_stmt(),
            Some(SyntaxKind::KwContinue) => self.parse_continue_stmt(),
            Some(SyntaxKind::KwThrow) => self.parse_throw_stmt(),
            Some(SyntaxKind::KwTry) => self.parse_try_stmt(),
            Some(SyntaxKind::KwSwitch) => self.parse_switch_stmt(),
            Some(SyntaxKind::KwSynchronized) => self.parse_synchronized_stmt(),
            Some(SyntaxKind::KwAssert) => self.parse_assert_stmt(),
            Some(SyntaxKind::KwYield) => self.parse_yield_stmt(),
            _ if self.type_decl_kind_ahead().is_some() => self.parse_type_decl(),
            Some(SyntaxKind::Ident) if self.nth_sig_kind(1) == Some(SyntaxKind::Colon) => {
                self.node(SyntaxKind::LabeledStmt, |p| {
                    p.bump();
                    p.bump();
                    p.parse_statement();
                });
            }
            _ if self.looks_like_local_var_decl() => self.parse_local_var_decl_stmt(),
            Some(_) => {
                self.node(SyntaxKind::ExprStmt, |p| {
                    p.parse_expr();
                    p.expect(SyntaxKind::Semi);
                });
            }
            None => self.error_bump("expected statement"),
        }
        self.finish_node();
    }

    fn parse_local_var_decl_stmt(&mut self) {
        self.node(SyntaxKind::LocalVarDeclStmt, |p| {
            p.parse_modifiers();
            p.parse_type_ref();
            p.parse_var_decl_list();
            p.expect(SyntaxKind::Semi);
        });
    }

    fn parse_local_var_decl_no_semi(&mut self) {
        self.node(SyntaxKind::LocalVarDeclNoSemi, |p| {
            p.parse_modifiers();
            p.parse_type_ref();
            p.parse_var_decl_list();
        });
    }

    fn parse_expr_list_node(&mut self) {
        self.node(SyntaxKind::ExprList, |p| {
            loop {
                p.parse_expr();
                if p.at(SyntaxKind::Comma) {
                    p.bump();
                } else {
                    break;
                }
            }
        });
    }

    fn parse_if_stmt(&mut self) {
        self.node(SyntaxKind::IfStmt, |p| {
            p.expect(SyntaxKind::KwIf);
            p.expect(SyntaxKind::LParen);
            p.parse_expr();
            p.expect(SyntaxKind::RParen);
            p.parse_statement();
            if p.at(SyntaxKind::KwElse) {
                p.node(SyntaxKind::ElseClause, |p| {
                    p.bump();
                    p.parse_statement();
                });
            }
        });
    }

    fn parse_while_stmt(&mut self) {
        self.node(SyntaxKind::WhileStmt, |p| {
            p.expect(SyntaxKind::KwWhile);
            p.expect(SyntaxKind::LParen);
            p.parse_expr();
            p.expect(SyntaxKind::RParen);
            p.parse_statement();
        });
    }

    fn parse_do_while_stmt(&mut self) {
        self.node(SyntaxKind::DoWhileStmt, |p| {
            p.expect(SyntaxKind::KwDo);
            p.parse_statement();
            p.expect(SyntaxKind::KwWhile);
            p.expect(SyntaxKind::LParen);
            p.parse_expr();
            p.expect(SyntaxKind::RParen);
            p.expect(SyntaxKind::Semi);
        });
    }

    fn parse_for_stmt(&mut self) {
        self.node(SyntaxKind::ForStmt, |p| {
            p.expect(SyntaxKind::KwFor);
            p.expect(SyntaxKind::LParen);
            if !p.at(SyntaxKind::Semi) {
                p.node(SyntaxKind::ForInit, |p| {
                    if p.looks_like_local_var_decl() {
                        p.parse_local_var_decl_no_semi();
                    } else {
                        p.parse_expr_list_node();
                    }
                });
            }
            p.expect(SyntaxKind::Semi);
            if !p.at(SyntaxKind::Semi) {
                p.parse_expr();
            }
            p.expect(SyntaxKind::Semi);
            if !p.at(SyntaxKind::RParen) {
                p.parse_expr_list_node();
            }
            p.expect(SyntaxKind::RParen);
            p.parse_statement();
        });
    }

    fn parse_enhanced_for_stmt(&mut self) {
        self.node(SyntaxKind::EnhancedForStmt, |p| {
            p.expect(SyntaxKind::KwFor);
            p.expect(SyntaxKind::LParen);
            p.parse_modifiers();
            p.parse_type_ref();
            p.expect_ident();
            p.expect(SyntaxKind::Colon);
            p.parse_expr();
            p.expect(SyntaxKind::RParen);
            p.parse_statement();
        });
    }

    fn parse_return_stmt(&mut self) {
        self.node(SyntaxKind::ReturnStmt, |p| {
            p.expect(SyntaxKind::KwReturn);
            if !p.at(SyntaxKind::Semi) {
                p.parse_expr();
            }
            p.expect(SyntaxKind::Semi);
        });
    }

    fn parse_break_stmt(&mut self) {
        self.node(SyntaxKind::BreakStmt, |p| {
            p.expect(SyntaxKind::KwBreak);
            if p.at(SyntaxKind::Ident) {
                p.bump();
            }
            p.expect(SyntaxKind::Semi);
        });
    }

    fn parse_continue_stmt(&mut self) {
        self.node(SyntaxKind::ContinueStmt, |p| {
            p.expect(SyntaxKind::KwContinue);
            if p.at(SyntaxKind::Ident) {
                p.bump();
            }
            p.expect(SyntaxKind::Semi);
        });
    }

    fn parse_throw_stmt(&mut self) {
        self.node(SyntaxKind::ThrowStmt, |p| {
            p.expect(SyntaxKind::KwThrow);
            p.parse_expr();
            p.expect(SyntaxKind::Semi);
        });
    }

    fn parse_try_stmt(&mut self) {
        self.node(SyntaxKind::TryStmt, |p| {
            p.expect(SyntaxKind::KwTry);
            if p.at(SyntaxKind::LParen) {
                p.node(SyntaxKind::ResourceList, |p| {
                    p.bump();
                    while !p.at(SyntaxKind::RParen) && !p.at_eof() {
                        let before = p.pos;
                        p.node(SyntaxKind::Resource, |p| {
                            if p.looks_like_local_var_decl() {
                                p.parse_local_var_decl_no_semi();
                            } else {
                                p.parse_expr();
                            }
                        });
                        if p.at(SyntaxKind::Semi) {
                            p.bump();
                        } else {
                            break;
                        }
                        if p.pos == before {
                            break;
                        }
                    }
                    p.expect(SyntaxKind::RParen);
                });
            }
            p.parse_block();
            while p.at(SyntaxKind::KwCatch) {
                p.node(SyntaxKind::CatchClause, |p| {
                    p.expect(SyntaxKind::KwCatch);
                    p.expect(SyntaxKind::LParen);
                    p.parse_modifiers();
                    p.parse_type_list();
                    while p.at(SyntaxKind::Pipe) {
                        p.bump();
                        p.parse_type_ref();
                    }
                    p.expect_ident();
                    p.expect(SyntaxKind::RParen);
                    p.parse_block();
                });
            }
            if p.at(SyntaxKind::KwFinally) {
                p.node(SyntaxKind::FinallyClause, |p| {
                    p.bump();
                    p.parse_block();
                });
            }
        });
    }

    fn parse_switch_stmt(&mut self) {
        self.node(SyntaxKind::SwitchStmt, |p| {
            p.expect(SyntaxKind::KwSwitch);
            p.expect(SyntaxKind::LParen);
            p.parse_expr();
            p.expect(SyntaxKind::RParen);
            p.expect(SyntaxKind::LBrace);
            while !p.at(SyntaxKind::RBrace) && !p.at_eof() {
                let before = p.pos;
                if p.at(SyntaxKind::KwCase) || p.at(SyntaxKind::KwDefault) {
                    p.parse_switch_case();
                } else {
                    p.error_bump("expected switch label");
                }
                if p.pos == before {
                    p.error_bump("unexpected token in switch");
                }
            }
            p.expect(SyntaxKind::RBrace);
        });
    }

    fn parse_switch_case(&mut self) {
        self.node(SyntaxKind::SwitchCase, |p| {
            p.parse_switch_label();
            while !p.at(SyntaxKind::KwCase)
                && !p.at(SyntaxKind::KwDefault)
                && !p.at(SyntaxKind::RBrace)
                && !p.at_eof()
            {
                let before = p.pos;
                p.parse_statement();
                if p.pos == before {
                    p.error_bump("unexpected token in switch case");
                }
            }
        });
    }

    fn parse_switch_label(&mut self) {
        self.node(SyntaxKind::SwitchLabel, |p| {
            if p.at(SyntaxKind::KwCase) {
                p.bump();
                p.parse_expr_list_node();
            } else if p.at(SyntaxKind::KwDefault) {
                p.bump();
            } else {
                p.error("expected switch label");
                return;
            }
            if p.at(SyntaxKind::Colon) || p.at(SyntaxKind::Semi) || p.at(SyntaxKind::Arrow) {
                p.bump();
            } else {
                p.error("expected `:`, `;`, or `->` after switch label");
            }
        });
    }

    fn parse_synchronized_stmt(&mut self) {
        self.node(SyntaxKind::SynchronizedStmt, |p| {
            p.expect(SyntaxKind::KwSynchronized);
            p.expect(SyntaxKind::LParen);
            p.parse_expr();
            p.expect(SyntaxKind::RParen);
            p.parse_block();
        });
    }

    fn parse_assert_stmt(&mut self) {
        self.node(SyntaxKind::AssertStmt, |p| {
            p.expect(SyntaxKind::KwAssert);
            p.parse_expr();
            if p.at(SyntaxKind::Colon) {
                p.bump();
                p.parse_expr();
            }
            p.expect(SyntaxKind::Semi);
        });
    }

    fn parse_yield_stmt(&mut self) {
        self.node(SyntaxKind::YieldStmt, |p| {
            p.expect(SyntaxKind::KwYield);
            p.parse_expr();
            p.expect(SyntaxKind::Semi);
        });
    }

    // ------------------------------------------------------------------
    // Expressions
    // ------------------------------------------------------------------

    fn parse_expr(&mut self) {
        self.start_node(SyntaxKind::Expr);
        self.parse_assignment_inner();
        self.finish_node();
    }

    fn parse_assignment_inner(&mut self) {
        let start = self.children_len();
        self.parse_ternary_inner();
        if self.peek_kind().is_some_and(Self::is_assign_op) {
            let children = self.take_children_from(start);
            let lhs = self.make_node(SyntaxKind::Expr, children);
            self.start_node_with_children(
                SyntaxKind::AssignmentExpr,
                vec![SyntaxElement::Node(lhs)],
            );
            self.parse_assign_op();
            self.parse_expr();
            self.finish_node();
        }
    }

    fn is_assign_op(kind: SyntaxKind) -> bool {
        matches!(
            kind,
            SyntaxKind::Eq
                | SyntaxKind::PlusEq
                | SyntaxKind::MinusEq
                | SyntaxKind::StarEq
                | SyntaxKind::SlashEq
                | SyntaxKind::PercentEq
                | SyntaxKind::AmpEq
                | SyntaxKind::PipeEq
                | SyntaxKind::CaretEq
                | SyntaxKind::ShlEq
                | SyntaxKind::ShrEq
                | SyntaxKind::UshrEq
        )
    }

    fn parse_assign_op(&mut self) {
        self.node(SyntaxKind::AssignOp, |p| {
            if p.peek_kind().is_some_and(Self::is_assign_op) {
                p.bump();
            } else {
                p.error("expected assignment operator");
            }
        });
    }

    fn parse_ternary_inner(&mut self) {
        let start = self.children_len();
        self.parse_binary_inner(1);
        if self.at(SyntaxKind::Question) {
            let children = self.take_children_from(start);
            let cond = self.make_node(SyntaxKind::Expr, children);
            self.start_node_with_children(SyntaxKind::TernaryExpr, vec![SyntaxElement::Node(cond)]);
            self.bump();
            self.parse_expr();
            self.expect(SyntaxKind::Colon);
            self.parse_expr();
            self.finish_node();
        }
    }

    fn binary_precedence(kind: SyntaxKind) -> Option<u8> {
        Some(match kind {
            SyntaxKind::PipePipe => 1,
            SyntaxKind::AmpAmp => 2,
            SyntaxKind::Pipe => 3,
            SyntaxKind::Caret => 4,
            SyntaxKind::Amp => 5,
            SyntaxKind::EqEq | SyntaxKind::BangEq => 6,
            SyntaxKind::Lt | SyntaxKind::Gt | SyntaxKind::LtEq | SyntaxKind::GtEq => 7,
            SyntaxKind::Shl | SyntaxKind::Shr | SyntaxKind::Ushr => 8,
            SyntaxKind::Plus | SyntaxKind::Minus => 9,
            SyntaxKind::Star | SyntaxKind::Slash | SyntaxKind::Percent => 10,
            _ => return None,
        })
    }

    fn parse_binary_inner(&mut self, min_precedence: u8) {
        let start = self.children_len();
        self.parse_unary_concrete();
        loop {
            if self.at(SyntaxKind::KwInstanceof) && min_precedence <= 7 {
                let children = self.take_children_from(start);
                let value = self.make_node(SyntaxKind::Expr, children);
                self.start_node_with_children(
                    SyntaxKind::InstanceofExpr,
                    vec![SyntaxElement::Node(value)],
                );
                self.bump();
                self.parse_type_ref();
                self.finish_node();
                continue;
            }
            let Some(kind) = self.peek_kind() else {
                break;
            };
            let Some(precedence) = Self::binary_precedence(kind) else {
                break;
            };
            if precedence < min_precedence {
                break;
            }
            let children = self.take_children_from(start);
            let lhs = self.make_node(SyntaxKind::Expr, children);
            self.start_node_with_children(SyntaxKind::BinaryExpr, vec![SyntaxElement::Node(lhs)]);
            self.parse_binary_op();
            self.start_node(SyntaxKind::Expr);
            self.parse_binary_inner(precedence + 1);
            self.finish_node();
            self.finish_node();
        }
    }

    fn parse_binary_op(&mut self) {
        self.node(SyntaxKind::BinaryOp, |p| {
            if p.peek_kind()
                .is_some_and(|kind| Self::binary_precedence(kind).is_some())
            {
                p.bump();
            } else {
                p.error("expected binary operator");
            }
        });
    }

    fn parse_unary_concrete(&mut self) {
        if let Some(kind) = self.peek_kind()
            && Self::is_unary_op(kind)
        {
            self.start_node(SyntaxKind::UnaryExpr);
            self.parse_unary_op();
            self.start_node(SyntaxKind::Expr);
            self.parse_unary_concrete();
            self.finish_node();
            self.finish_node();
            return;
        }
        if self.at(SyntaxKind::LParen) && self.looks_like_cast() {
            self.start_node(SyntaxKind::CastExpr);
            self.bump();
            self.parse_type_ref();
            while self.at(SyntaxKind::Amp) {
                self.bump();
                self.parse_type_ref();
            }
            self.expect(SyntaxKind::RParen);
            self.start_node(SyntaxKind::Expr);
            self.parse_unary_concrete();
            self.finish_node();
            self.finish_node();
            return;
        }
        self.parse_postfix_concrete();
    }

    fn is_unary_op(kind: SyntaxKind) -> bool {
        matches!(
            kind,
            SyntaxKind::Plus
                | SyntaxKind::Minus
                | SyntaxKind::PlusPlus
                | SyntaxKind::MinusMinus
                | SyntaxKind::Bang
                | SyntaxKind::Tilde
        )
    }

    fn parse_unary_op(&mut self) {
        self.node(SyntaxKind::UnaryOp, |p| {
            if p.peek_kind().is_some_and(Self::is_unary_op) {
                p.bump();
            } else {
                p.error("expected unary operator");
            }
        });
    }

    fn parse_postfix_concrete(&mut self) {
        let start = self.children_len();
        self.parse_primary_concrete();
        loop {
            match self.peek_kind() {
                Some(SyntaxKind::LParen) => {
                    let children = self.take_children_from(start);
                    let callee = self.make_node(SyntaxKind::Expr, children);
                    self.start_node_with_children(
                        SyntaxKind::CallExpr,
                        vec![SyntaxElement::Node(callee)],
                    );
                    self.parse_arg_list();
                    self.finish_node();
                }
                Some(SyntaxKind::Dot) => {
                    let children = self.take_children_from(start);
                    let receiver = self.make_node(SyntaxKind::Expr, children);
                    if self.nth_sig_kind(1) == Some(SyntaxKind::KwNew) {
                        self.start_node_with_children(
                            SyntaxKind::NewExpr,
                            vec![SyntaxElement::Node(receiver)],
                        );
                        self.bump();
                        self.bump();
                        self.parse_base_type_ref();
                        self.parse_arg_list();
                        if self.at(SyntaxKind::LBrace) {
                            self.parse_class_body();
                        }
                        self.finish_node();
                        continue;
                    }
                    self.start_node_with_children(
                        SyntaxKind::FieldAccessExpr,
                        vec![SyntaxElement::Node(receiver)],
                    );
                    self.bump();
                    if self.at(SyntaxKind::Lt) {
                        self.parse_type_args();
                    }
                    if self.at(SyntaxKind::KwClass)
                        || self.at(SyntaxKind::KwThis)
                        || self.at(SyntaxKind::KwSuper)
                    {
                        self.node(SyntaxKind::NameExpr, |p| {
                            p.bump();
                        });
                    } else {
                        self.expect_ident();
                    }
                    self.finish_node();
                }
                Some(SyntaxKind::LBracket) => {
                    let children = self.take_children_from(start);
                    let array = self.make_node(SyntaxKind::Expr, children);
                    self.start_node_with_children(
                        SyntaxKind::ArrayAccessExpr,
                        vec![SyntaxElement::Node(array)],
                    );
                    self.bump();
                    self.parse_expr();
                    self.expect(SyntaxKind::RBracket);
                    self.finish_node();
                }
                Some(SyntaxKind::PlusPlus | SyntaxKind::MinusMinus) => {
                    let children = self.take_children_from(start);
                    let operand = self.make_node(SyntaxKind::Expr, children);
                    self.start_node_with_children(
                        SyntaxKind::PostfixExpr,
                        vec![SyntaxElement::Node(operand)],
                    );
                    self.parse_postfix_op();
                    self.finish_node();
                }
                Some(SyntaxKind::ColonColon) => {
                    let children = self.take_children_from(start);
                    let receiver = self.make_node(SyntaxKind::Expr, children);
                    self.start_node_with_children(
                        SyntaxKind::MethodRefExpr,
                        vec![SyntaxElement::Node(receiver)],
                    );
                    self.bump();
                    if self.at(SyntaxKind::Lt) {
                        self.parse_type_args();
                    }
                    if self.at(SyntaxKind::KwNew) {
                        self.bump();
                    } else {
                        self.expect_ident();
                    }
                    self.finish_node();
                }
                _ => break,
            }
        }
    }

    fn parse_postfix_op(&mut self) {
        self.node(SyntaxKind::PostfixOp, |p| {
            if p.at(SyntaxKind::PlusPlus) || p.at(SyntaxKind::MinusMinus) {
                p.bump();
            } else {
                p.error("expected `++` or `--`");
            }
        });
    }

    fn parse_primary_concrete(&mut self) {
        let Some(kind) = self.peek_kind() else {
            self.error_bump("expected expression");
            return;
        };
        if self.looks_like_class_literal() {
            self.node(SyntaxKind::ClassLiteralExpr, |p| {
                p.parse_type_ref();
                p.expect(SyntaxKind::Dot);
                p.expect(SyntaxKind::KwClass);
            });
            return;
        }
        match kind {
            kind if kind.is_literal() => {
                self.node(SyntaxKind::LiteralExpr, |p| p.parse_literal());
            }
            SyntaxKind::Ident => {
                if self.nth_sig_kind(1) == Some(SyntaxKind::Arrow) {
                    self.parse_lambda();
                } else {
                    self.node(SyntaxKind::NameExpr, |p| {
                        p.bump();
                    });
                }
            }
            SyntaxKind::LParen => {
                if self.looks_like_lambda() {
                    self.parse_lambda();
                } else {
                    self.node(SyntaxKind::ParenExpr, |p| {
                        p.bump();
                        p.parse_expr();
                        p.expect(SyntaxKind::RParen);
                    });
                }
            }
            SyntaxKind::KwThis => self.node(SyntaxKind::ThisExpr, |p| {
                p.bump();
            }),
            SyntaxKind::KwSuper => self.node(SyntaxKind::SuperExpr, |p| {
                p.bump();
            }),
            SyntaxKind::KwNew => self.parse_new_expr(),
            SyntaxKind::KwSwitch => self.parse_switch_expr(),
            SyntaxKind::LBrace => self.parse_array_init(),
            _ => self.error_bump("expected expression"),
        }
    }

    fn parse_literal(&mut self) {
        self.node(SyntaxKind::Literal, |p| {
            if p.peek_kind().is_some_and(SyntaxKind::is_literal) {
                p.bump();
            } else {
                p.error("expected literal");
            }
        });
    }

    fn parse_arg_list(&mut self) {
        self.node(SyntaxKind::ArgList, |p| {
            p.expect(SyntaxKind::LParen);
            if !p.at(SyntaxKind::RParen) {
                loop {
                    p.parse_expr();
                    if p.at(SyntaxKind::Comma) {
                        p.bump();
                    } else {
                        break;
                    }
                }
            }
            p.expect(SyntaxKind::RParen);
        });
    }

    fn parse_new_expr(&mut self) {
        let new_idx = self.sig_index(0).unwrap_or(self.pos);
        let after_new = self.sig_after(new_idx);
        let is_array = self
            .scan_base_type_end(after_new)
            .is_some_and(|after_type| self.kind_at_raw(after_type) == Some(SyntaxKind::LBracket));
        if is_array {
            self.node(SyntaxKind::NewArrayExpr, |p| {
                p.expect(SyntaxKind::KwNew);
                p.parse_base_type_ref();
                while p.at(SyntaxKind::LBracket) {
                    p.node(SyntaxKind::ArrayDim, |p| {
                        p.bump();
                        if !p.at(SyntaxKind::RBracket) {
                            p.parse_expr();
                        }
                        p.expect(SyntaxKind::RBracket);
                    });
                }
                if p.at(SyntaxKind::LBrace) {
                    p.parse_array_init();
                }
            });
        } else {
            self.node(SyntaxKind::NewExpr, |p| {
                p.expect(SyntaxKind::KwNew);
                p.parse_base_type_ref();
                p.parse_arg_list();
                if p.at(SyntaxKind::LBrace) {
                    p.parse_class_body();
                }
            });
        }
    }

    fn parse_array_init(&mut self) {
        self.node(SyntaxKind::ArrayInit, |p| {
            p.expect(SyntaxKind::LBrace);
            if !p.at(SyntaxKind::RBrace) {
                p.node(SyntaxKind::ArrayInitList, |p| {
                    loop {
                        p.node(SyntaxKind::ArrayInitElement, |p| {
                            if p.at(SyntaxKind::LBrace) {
                                p.parse_array_init();
                            } else if p.at(SyntaxKind::At) {
                                p.parse_annotation();
                            } else {
                                p.parse_expr();
                            }
                        });
                        if p.at(SyntaxKind::Comma) {
                            p.bump();
                            if p.at(SyntaxKind::RBrace) {
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                });
            }
            p.expect(SyntaxKind::RBrace);
        });
    }

    fn parse_lambda(&mut self) {
        self.node(SyntaxKind::LambdaExpr, |p| {
            p.node(SyntaxKind::LambdaParams, |p| {
                if p.at(SyntaxKind::Ident) {
                    p.bump();
                } else {
                    p.expect(SyntaxKind::LParen);
                    if !p.at(SyntaxKind::RParen) {
                        loop {
                            if p.at(SyntaxKind::Ident)
                                && matches!(
                                    p.nth_sig_kind(1),
                                    Some(SyntaxKind::Comma | SyntaxKind::RParen)
                                )
                            {
                                p.bump();
                            } else {
                                p.parse_param();
                            }
                            if p.at(SyntaxKind::Comma) {
                                p.bump();
                            } else {
                                break;
                            }
                        }
                    }
                    p.expect(SyntaxKind::RParen);
                }
            });
            p.expect(SyntaxKind::Arrow);
            p.node(SyntaxKind::LambdaBody, |p| {
                if p.at(SyntaxKind::LBrace) {
                    p.parse_block();
                } else {
                    p.parse_expr();
                }
            });
        });
    }

    fn parse_switch_expr(&mut self) {
        self.node(SyntaxKind::SwitchExpr, |p| {
            p.expect(SyntaxKind::KwSwitch);
            p.expect(SyntaxKind::LParen);
            p.parse_expr();
            p.expect(SyntaxKind::RParen);
            p.expect(SyntaxKind::LBrace);
            while !p.at(SyntaxKind::RBrace) && !p.at_eof() {
                let before = p.pos;
                p.node(SyntaxKind::SwitchExprCase, |p| {
                    p.parse_switch_label();
                    p.parse_expr();
                    if p.at(SyntaxKind::Semi) {
                        p.bump();
                    }
                });
                if p.pos == before {
                    p.error_bump("unexpected token in switch expression");
                }
            }
            p.expect(SyntaxKind::RBrace);
        });
    }
}

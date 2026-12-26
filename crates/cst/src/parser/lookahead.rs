//! High-level lookahead predicates and declaration classification.

use super::Parser;
use crate::SyntaxKind;

impl<'a> Parser<'a> {
    pub(super) fn type_decl_kind_at(&self, idx: usize) -> Option<SyntaxKind> {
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

    pub(super) fn type_decl_kind_ahead(&self) -> Option<SyntaxKind> {
        self.type_decl_kind_at(self.pos)
    }

    pub(super) fn member_kind_ahead(&self) -> Option<SyntaxKind> {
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

    pub(super) fn looks_like_local_var_decl(&self) -> bool {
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

    pub(super) fn for_is_enhanced(&self) -> bool {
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

    pub(super) fn looks_like_class_literal(&self) -> bool {
        let Some(after_type) = self.scan_type_end(self.pos) else {
            return false;
        };
        if self.kind_at_raw(after_type) != Some(SyntaxKind::Dot) {
            return false;
        }
        self.kind_after(after_type) == Some(SyntaxKind::KwClass)
    }

    pub(super) fn looks_like_cast(&self) -> bool {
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

    pub(super) fn looks_like_lambda(&self) -> bool {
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
}

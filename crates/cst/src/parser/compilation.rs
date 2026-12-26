//! Compilation unit parsing: packages, imports, and qualified names.

use super::Parser;
use crate::SyntaxKind;

impl<'a> Parser<'a> {
    pub(super) fn parse_compilation_unit(&mut self) {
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

    pub(super) fn parse_package_decl(&mut self) {
        self.node(SyntaxKind::PackageDecl, |p| {
            p.expect(SyntaxKind::KwPackage);
            p.parse_qualified_name();
            p.expect(SyntaxKind::Semi);
        });
    }

    pub(super) fn parse_import_decl(&mut self) {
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

    pub(super) fn parse_qualified_name(&mut self) {
        self.node(SyntaxKind::QualifiedName, |p| {
            p.expect_ident();
            while p.at(SyntaxKind::Dot) && p.nth_sig_kind(1) == Some(SyntaxKind::Ident) {
                p.bump();
                p.bump();
            }
        });
    }
}

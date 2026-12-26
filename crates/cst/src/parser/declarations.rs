//! Type declarations, modifiers, annotations, and class bodies.

use super::Parser;
use crate::SyntaxKind;

impl<'a> Parser<'a> {
    pub(super) fn parse_type_decl(&mut self) {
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

    pub(super) fn parse_modifiers(&mut self) {
        loop {
            if self.at(SyntaxKind::At) && self.nth_sig_kind(1) != Some(SyntaxKind::KwInterface) {
                self.node(SyntaxKind::Modifier, |p| p.parse_annotation());
            } else if let Some(kind) = self.peek_kind()
                && Self::is_modifier_keyword(kind)
            {
                self.node(SyntaxKind::Modifier, |p| {
                    p.bump();
                });
            } else if self.at(SyntaxKind::Ident)
                && self.sig_index(0).is_some_and(|idx| {
                    &self.src[self.tokens[idx].start..self.tokens[idx].end] == "non"
                })
                && self.nth_sig_kind(1) == Some(SyntaxKind::Minus)
                && self.nth_sig_kind(2) == Some(SyntaxKind::KwSealed)
            {
                self.node(SyntaxKind::Modifier, |p| {
                    p.bump();
                    p.bump();
                    p.bump();
                });
            } else {
                break;
            }
        }
    }

    pub(super) fn parse_annotation(&mut self) {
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

    pub(super) fn parse_class_decl(&mut self) {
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

    pub(super) fn parse_interface_decl(&mut self) {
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

    pub(super) fn parse_enum_decl(&mut self) {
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

    pub(super) fn parse_enum_constant(&mut self) {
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

    pub(super) fn parse_record_decl(&mut self) {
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

    pub(super) fn parse_annotation_type_decl(&mut self) {
        self.node(SyntaxKind::AnnotationTypeDecl, |p| {
            p.parse_modifiers();
            p.expect(SyntaxKind::At);
            p.expect(SyntaxKind::KwInterface);
            p.expect_ident();
            p.parse_class_body();
        });
    }

    pub(super) fn parse_class_body(&mut self) {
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
}

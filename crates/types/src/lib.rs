//! Minimal, `no_std` Java type inference built on top of `sprocket-cst`.
//!
//! This is intentionally a small, conservative inference engine: it resolves
//! primitives, arrays, strings, locally declared classes, fields, methods,
//! parameters, and local variables, and reports clear type errors while
//! treating unknown external types as compatible to avoid false positives.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use sprocket_cst::{SyntaxKind, SyntaxNode, TextRange, parse};

/// Java type inferred by the checker.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Ty {
    Void,
    Boolean,
    Byte,
    Short,
    Char,
    Int,
    Long,
    Float,
    Double,
    Null,
    String,
    Class(String),
    Array(Box<Ty>),
    Unknown,
}

impl Ty {
    #[must_use]
    pub const fn is_numeric(&self) -> bool {
        matches!(
            self,
            Self::Byte
                | Self::Short
                | Self::Char
                | Self::Int
                | Self::Long
                | Self::Float
                | Self::Double
        )
    }

    #[must_use]
    pub const fn is_integral(&self) -> bool {
        matches!(
            self,
            Self::Byte | Self::Short | Self::Char | Self::Int | Self::Long
        )
    }

    #[must_use]
    pub fn is_reference(&self) -> bool {
        matches!(
            self,
            Self::String | Self::Class(_) | Self::Array(_) | Self::Null
        )
    }

    #[must_use]
    pub fn is_unknown(&self) -> bool {
        matches!(self, Self::Unknown)
    }

    #[must_use]
    pub fn display_name(&self) -> String {
        match self {
            Self::Void => "void".into(),
            Self::Boolean => "boolean".into(),
            Self::Byte => "byte".into(),
            Self::Short => "short".into(),
            Self::Char => "char".into(),
            Self::Int => "int".into(),
            Self::Long => "long".into(),
            Self::Float => "float".into(),
            Self::Double => "double".into(),
            Self::Null => "null".into(),
            Self::String => "String".into(),
            Self::Class(name) => name.clone(),
            Self::Array(element) => format!("{}[]", element.display_name()),
            Self::Unknown => "unknown".into(),
        }
    }

    #[must_use]
    pub fn numeric_rank(&self) -> Option<u8> {
        Some(match self {
            Self::Byte => 1,
            Self::Short => 2,
            Self::Char => 2,
            Self::Int => 3,
            Self::Long => 4,
            Self::Float => 5,
            Self::Double => 6,
            _ => return None,
        })
    }

    #[must_use]
    pub fn is_boolean(&self) -> bool {
        matches!(self, Self::Boolean)
    }
}

impl fmt::Display for Ty {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.display_name())
    }
}

/// A type diagnostic produced by inference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeError {
    pub message: String,
    pub range: TextRange,
    pub code: &'static str,
}

impl TypeError {
    fn new(code: &'static str, message: impl Into<String>, range: TextRange) -> Self {
        Self {
            code,
            message: message.into(),
            range,
        }
    }
}

/// Result of type inference over a compilation unit.
#[derive(Debug, Clone, Default)]
pub struct InferResult {
    pub diagnostics: Vec<TypeError>,
    pub expression_types: Vec<(TextRange, Ty)>,
}

impl InferResult {
    #[must_use]
    pub fn has_errors(&self) -> bool {
        !self.diagnostics.is_empty()
    }

    #[must_use]
    pub fn type_at(&self, offset: usize) -> Option<&Ty> {
        self.expression_types
            .iter()
            .find(|(range, _)| range.contains(offset))
            .map(|(_, ty)| ty)
    }
}

#[derive(Debug, Clone)]
struct MethodSig {
    name: String,
    return_ty: Ty,
    params: Vec<Ty>,
}

#[derive(Debug, Clone, Default)]
struct ClassInfo {
    fields: BTreeMap<String, Ty>,
    methods: BTreeMap<String, Vec<MethodSig>>,
    super_name: Option<String>,
}

/// Infer types for a parsed Java source string.
#[must_use]
pub fn infer_source(source: &str) -> InferResult {
    let parsed = parse(source);
    infer(&parsed.syntax())
}

/// Infer types for a CST node (usually a `CompilationUnit`).
#[must_use]
pub fn infer(root: &SyntaxNode) -> InferResult {
    let mut checker = Checker::new(root);
    checker.collect_imports_and_classes();
    checker.check_units();
    InferResult {
        diagnostics: checker.diagnostics,
        expression_types: checker.expression_types,
    }
}

/// Convenience helper returning only diagnostics.
#[must_use]
pub fn check(root: &SyntaxNode) -> Vec<TypeError> {
    infer(root).diagnostics
}

struct Checker<'a> {
    root: &'a SyntaxNode,
    imports: BTreeMap<String, String>,
    wildcard_imports: Vec<String>,
    classes: BTreeMap<String, ClassInfo>,
    declared_types: Vec<SyntaxNode>,
    scopes: Vec<BTreeMap<String, Ty>>,
    current_class: Option<String>,
    current_return: Option<Ty>,
    diagnostics: Vec<TypeError>,
    expression_types: Vec<(TextRange, Ty)>,
}

impl<'a> Checker<'a> {
    fn new(root: &'a SyntaxNode) -> Self {
        Self {
            root,
            imports: BTreeMap::new(),
            wildcard_imports: Vec::new(),
            classes: BTreeMap::new(),
            declared_types: Vec::new(),
            scopes: Vec::new(),
            current_class: None,
            current_return: None,
            diagnostics: Vec::new(),
            expression_types: Vec::new(),
        }
    }

    fn collect_imports_and_classes(&mut self) {
        for node in self.root.descendants() {
            if node.kind() == SyntaxKind::ImportDecl {
                let path = node
                    .child_node(SyntaxKind::ImportPath)
                    .map(|path| non_trivia_text(&path))
                    .unwrap_or_default();
                if let Some(prefix) = path.strip_suffix(".*") {
                    self.wildcard_imports.push(prefix.to_string());
                } else if let Some((_, simple)) = path.rsplit_once('.') {
                    self.imports.insert(simple.to_string(), path.clone());
                }
            }
        }
        // Collect all declared types (including nested types).
        let mut pending = Vec::new();
        collect_type_decls(self.root, &mut pending);
        self.declared_types = pending;
        for decl in &self.declared_types {
            let Some(concrete) = decl.first_child_node() else {
                continue;
            };
            let Some(name) = concrete.child_token(SyntaxKind::Ident) else {
                continue;
            };
            let name = name.text().to_string();
            let info = self.collect_class_info(concrete, &name);
            self.classes.insert(name, info);
        }
    }

    fn collect_class_info(&self, concrete: &SyntaxNode, _class_name: &str) -> ClassInfo {
        let mut info = ClassInfo::default();
        if let Some(extends) = concrete.child_node(SyntaxKind::ExtendsClause) {
            if let Some(ty) = extends.child_node(SyntaxKind::TypeRef) {
                if let Ty::Class(name) = self.resolve_type_ref_node(&ty) {
                    info.super_name = Some(name);
                }
            }
        }
        let body = concrete.child_node(SyntaxKind::ClassBody).or_else(|| {
            concrete
                .child_node(SyntaxKind::EnumBody)
                .and_then(|body| body.child_node(SyntaxKind::ClassBody))
        });
        let Some(body) = body else {
            return info;
        };
        for member in body.children_nodes(SyntaxKind::Member) {
            let Some(member_node) = member.first_child_node() else {
                continue;
            };
            match member_node.kind() {
                SyntaxKind::FieldDecl => {
                    let ty = member_node
                        .child_node(SyntaxKind::TypeRef)
                        .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty));
                    if let Some(decls) = member_node.child_node(SyntaxKind::VarDeclList) {
                        for declarator in decls.children_nodes(SyntaxKind::VarDeclarator) {
                            if let Some(name) = declarator.child_token(SyntaxKind::Ident) {
                                info.fields.insert(name.text().to_string(), ty.clone());
                            }
                        }
                    }
                }
                SyntaxKind::MethodDecl => {
                    let name = member_node
                        .child_token(SyntaxKind::Ident)
                        .map(|token| token.text().to_string())
                        .unwrap_or_default();
                    let return_ty = member_node
                        .child_node(SyntaxKind::TypeRef)
                        .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty));
                    let params = self.collect_param_types(member_node);
                    info.methods
                        .entry(name.clone())
                        .or_default()
                        .push(MethodSig {
                            name,
                            return_ty,
                            params,
                        });
                }
                SyntaxKind::ConstructorDecl => {
                    let name = member_node
                        .child_token(SyntaxKind::Ident)
                        .map_or_else(String::new, |token| token.text().to_string());
                    let params = self.collect_param_types(member_node);
                    info.methods
                        .entry(name.clone())
                        .or_default()
                        .push(MethodSig {
                            name,
                            return_ty: Ty::Void,
                            params,
                        });
                }
                _ => {}
            }
        }
        info
    }

    fn collect_param_types(&self, method: &SyntaxNode) -> Vec<Ty> {
        let mut params = Vec::new();
        if let Some(list) = method.child_node(SyntaxKind::ParamList) {
            for param in list.children_nodes(SyntaxKind::Param) {
                let mut ty = param
                    .child_node(SyntaxKind::TypeRef)
                    .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty));
                if param.child_token(SyntaxKind::Ellipsis).is_some() {
                    ty = Ty::Array(Box::new(ty));
                }
                params.push(ty);
            }
        }
        params
    }

    fn check_units(&mut self) {
        for decl in self.declared_types.clone() {
            self.check_type_decl(&decl);
        }
    }

    fn check_type_decl(&mut self, decl: &SyntaxNode) {
        let Some(concrete) = decl.first_child_node() else {
            return;
        };
        let Some(name) = concrete.child_token(SyntaxKind::Ident) else {
            return;
        };
        let name = name.text().to_string();
        let previous_class = self.current_class.replace(name);
        if concrete.kind() == SyntaxKind::RecordDecl {
            if let Some(params) = concrete.child_node(SyntaxKind::ParamList) {
                self.push_scope();
                for param in params.children_nodes(SyntaxKind::Param) {
                    self.declare_param(&param);
                }
                self.pop_scope();
            }
        }
        let body = concrete
            .child_node(SyntaxKind::ClassBody)
            .or_else(|| concrete.child_node(SyntaxKind::EnumBody));
        if let Some(body) = body {
            self.check_class_body(&body);
        }
        self.current_class = previous_class;
    }

    fn check_class_body(&mut self, body: &SyntaxNode) {
        for member in body.children_nodes(SyntaxKind::Member) {
            let Some(member_node) = member.first_child_node() else {
                continue;
            };
            match member_node.kind() {
                SyntaxKind::FieldDecl => self.check_field_decl(member_node),
                SyntaxKind::MethodDecl => self.check_method_decl(member_node),
                SyntaxKind::ConstructorDecl => self.check_constructor_decl(member_node),
                SyntaxKind::InitializerBlock => {
                    if let Some(block) = member_node.child_node(SyntaxKind::Block) {
                        self.push_scope();
                        self.check_block(&block);
                        self.pop_scope();
                    }
                }
                SyntaxKind::TypeDecl => self.check_type_decl(member_node),
                _ => {}
            }
        }
    }

    fn check_field_decl(&mut self, field: &SyntaxNode) {
        let ty = field
            .child_node(SyntaxKind::TypeRef)
            .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty));
        let Some(decls) = field.child_node(SyntaxKind::VarDeclList) else {
            return;
        };
        for declarator in decls.children_nodes(SyntaxKind::VarDeclarator) {
            if let Some(init) = declarator.child_node(SyntaxKind::Expr) {
                let init_ty = self.infer_expr(&init);
                self.check_assignable(
                    &ty,
                    &init_ty,
                    &init,
                    "incompatible types in field initializer",
                );
            }
        }
    }

    fn check_method_decl(&mut self, method: &SyntaxNode) {
        let return_ty = method
            .child_node(SyntaxKind::TypeRef)
            .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty));
        let previous_return = self.current_return.replace(return_ty);
        self.push_scope();
        if let Some(params) = method.child_node(SyntaxKind::ParamList) {
            for param in params.children_nodes(SyntaxKind::Param) {
                self.declare_param(&param);
            }
        }
        if let Some(body) = method.child_node(SyntaxKind::Block) {
            self.check_block(&body);
        }
        self.pop_scope();
        self.current_return = previous_return;
    }

    fn check_constructor_decl(&mut self, constructor: &SyntaxNode) {
        let previous_return = self.current_return.take();
        self.push_scope();
        if let Some(params) = constructor.child_node(SyntaxKind::ParamList) {
            for param in params.children_nodes(SyntaxKind::Param) {
                self.declare_param(&param);
            }
        }
        if let Some(body) = constructor.child_node(SyntaxKind::Block) {
            self.check_block(&body);
        }
        self.pop_scope();
        self.current_return = previous_return;
    }

    fn declare_param(&mut self, param: &SyntaxNode) {
        let ty = param
            .child_node(SyntaxKind::TypeRef)
            .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty));
        if let Some(name) = param.child_token(SyntaxKind::Ident) {
            self.declare(name.text().to_string(), ty);
        }
    }

    fn push_scope(&mut self) {
        self.scopes.push(BTreeMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn declare(&mut self, name: String, ty: Ty) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, ty);
        }
    }

    fn lookup_var(&self, name: &str) -> Option<Ty> {
        for scope in self.scopes.iter().rev() {
            if let Some(ty) = scope.get(name) {
                return Some(ty.clone());
            }
        }
        if let Some(class) = &self.current_class
            && let Some(info) = self.classes.get(class)
            && let Some(ty) = info.fields.get(name)
        {
            return Some(ty.clone());
        }
        None
    }

    fn lookup_method(&self, class: &str, name: &str) -> Option<&MethodSig> {
        let mut current = Some(class.to_string());
        let mut guard = 0;
        while let Some(class_name) = current {
            guard += 1;
            if guard > 32 {
                break;
            }
            let info = self.classes.get(&class_name)?;
            if let Some(methods) = info.methods.get(name)
                && let Some(sig) = methods.first()
            {
                return Some(sig);
            }
            current = info.super_name.clone();
        }
        None
    }

    fn check_block(&mut self, block: &SyntaxNode) {
        for statement in block.children_nodes(SyntaxKind::Statement) {
            self.check_statement(&statement);
        }
    }

    fn check_statement(&mut self, statement: &SyntaxNode) {
        let Some(node) = statement.first_child_node() else {
            return;
        };
        match node.kind() {
            SyntaxKind::Block => {
                self.push_scope();
                self.check_block(node);
                self.pop_scope();
            }
            SyntaxKind::LocalVarDeclStmt | SyntaxKind::LocalVarDeclNoSemi => {
                self.check_local_var_decl(node);
            }
            SyntaxKind::ExprStmt => {
                if let Some(expr) = node.child_node(SyntaxKind::Expr) {
                    self.infer_expr(&expr);
                }
            }
            SyntaxKind::IfStmt => self.check_if(node),
            SyntaxKind::WhileStmt => self.check_while(node),
            SyntaxKind::DoWhileStmt => self.check_do_while(node),
            SyntaxKind::ForStmt => self.check_for(node),
            SyntaxKind::EnhancedForStmt => self.check_enhanced_for(node),
            SyntaxKind::ReturnStmt => self.check_return(node),
            SyntaxKind::ThrowStmt => {
                if let Some(expr) = node.child_node(SyntaxKind::Expr) {
                    self.infer_expr(&expr);
                }
            }
            SyntaxKind::TryStmt => self.check_try(node),
            SyntaxKind::SwitchStmt => self.check_switch(node),
            SyntaxKind::SynchronizedStmt => {
                if let Some(expr) = node.child_node(SyntaxKind::Expr) {
                    self.infer_expr(&expr);
                }
                if let Some(body) = node.child_node(SyntaxKind::Block) {
                    self.push_scope();
                    self.check_block(&body);
                    self.pop_scope();
                }
            }
            SyntaxKind::AssertStmt => {
                let mut exprs = node.children_nodes(SyntaxKind::Expr);
                for expr in exprs.drain(..) {
                    self.infer_expr(&expr);
                }
            }
            SyntaxKind::YieldStmt => {
                if let Some(expr) = node.child_node(SyntaxKind::Expr) {
                    self.infer_expr(&expr);
                }
            }
            SyntaxKind::LabeledStmt => {
                for child in node.children_nodes(SyntaxKind::Statement) {
                    self.check_statement(&child);
                }
            }
            _ => {}
        }
    }

    fn check_local_var_decl(&mut self, node: &SyntaxNode) {
        let declared = node
            .child_node(SyntaxKind::TypeRef)
            .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty));
        let is_var = node
            .child_node(SyntaxKind::TypeRef)
            .is_some_and(|ty| non_trivia_text(&ty) == "var");
        let Some(decls) = node.child_node(SyntaxKind::VarDeclList) else {
            return;
        };
        for declarator in decls.children_nodes(SyntaxKind::VarDeclarator) {
            let mut ty = declared.clone();
            if let Some(init) = declarator.child_node(SyntaxKind::Expr) {
                let init_ty = self.infer_expr(&init);
                if is_var {
                    ty = init_ty.clone();
                } else {
                    self.check_assignable(
                        &declared,
                        &init_ty,
                        &init,
                        "incompatible types in variable initializer",
                    );
                }
            }
            if let Some(name) = declarator.child_token(SyntaxKind::Ident) {
                self.declare(name.text().to_string(), ty);
            }
        }
    }

    fn check_condition(&mut self, expr: &SyntaxNode) {
        let ty = self.infer_expr(expr);
        if !ty.is_unknown() && !ty.is_boolean() && !matches!(ty, Ty::Boolean) {
            self.diagnostics.push(TypeError::new(
                "E0001",
                format!("incompatible types: {} cannot be converted to boolean", ty),
                expr.range(),
            ));
        }
    }

    fn check_if(&mut self, node: &SyntaxNode) {
        if let Some(cond) = node.child_node(SyntaxKind::Expr) {
            self.check_condition(&cond);
        }
        for statement in node.children_nodes(SyntaxKind::Statement) {
            self.check_statement(&statement);
        }
        if let Some(else_clause) = node.child_node(SyntaxKind::ElseClause) {
            for statement in else_clause.children_nodes(SyntaxKind::Statement) {
                self.check_statement(&statement);
            }
        }
    }

    fn check_while(&mut self, node: &SyntaxNode) {
        if let Some(cond) = node.child_node(SyntaxKind::Expr) {
            self.check_condition(&cond);
        }
        if let Some(body) = node.child_node(SyntaxKind::Statement) {
            self.check_statement(&body);
        }
    }

    fn check_do_while(&mut self, node: &SyntaxNode) {
        if let Some(body) = node.child_node(SyntaxKind::Statement) {
            self.check_statement(&body);
        }
        if let Some(cond) = node.child_node(SyntaxKind::Expr) {
            self.check_condition(&cond);
        }
    }

    fn check_for(&mut self, node: &SyntaxNode) {
        self.push_scope();
        if let Some(init) = node.child_node(SyntaxKind::ForInit) {
            if let Some(decl) = init.child_node(SyntaxKind::LocalVarDeclNoSemi) {
                self.check_local_var_decl(&decl);
            } else if let Some(list) = init.child_node(SyntaxKind::ExprList) {
                for expr in list.children_nodes(SyntaxKind::Expr) {
                    self.infer_expr(&expr);
                }
            }
        }
        if let Some(cond) = node.child_node(SyntaxKind::Expr) {
            self.check_condition(&cond);
        }
        for list in node.children_nodes(SyntaxKind::ExprList) {
            for expr in list.children_nodes(SyntaxKind::Expr) {
                self.infer_expr(&expr);
            }
        }
        if let Some(body) = node.child_node(SyntaxKind::Statement) {
            self.check_statement(&body);
        }
        self.pop_scope();
    }

    fn check_enhanced_for(&mut self, node: &SyntaxNode) {
        self.push_scope();
        let declared = node
            .child_node(SyntaxKind::TypeRef)
            .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty));
        let iterable_ty = node
            .child_node(SyntaxKind::Expr)
            .map_or(Ty::Unknown, |expr| self.infer_expr(&expr));
        let element_ty = match iterable_ty {
            Ty::Array(element) => *element,
            _ => declared.clone(),
        };
        if let Some(name) = node.child_token(SyntaxKind::Ident) {
            self.declare(name.text().to_string(), element_ty);
        }
        if let Some(body) = node.child_node(SyntaxKind::Statement) {
            self.check_statement(&body);
        }
        self.pop_scope();
    }

    fn check_return(&mut self, node: &SyntaxNode) {
        let Some(expected) = self.current_return.clone() else {
            return;
        };
        if expected == Ty::Void {
            if let Some(value) = node.child_node(SyntaxKind::Expr) {
                self.infer_expr(&value);
                self.diagnostics.push(TypeError::new(
                    "E0002",
                    "incompatible types: unexpected return value",
                    node.range(),
                ));
            }
            return;
        }
        match node.child_node(SyntaxKind::Expr) {
            Some(value) => {
                let found = self.infer_expr(&value);
                self.check_assignable(
                    &expected,
                    &found,
                    &value,
                    "incompatible types in return statement",
                );
            }
            None => {
                self.diagnostics.push(TypeError::new(
                    "E0003",
                    format!("missing return value: expected {}", expected),
                    node.range(),
                ));
            }
        }
    }

    fn check_try(&mut self, node: &SyntaxNode) {
        self.push_scope();
        if let Some(resources) = node.child_node(SyntaxKind::ResourceList) {
            for resource in resources.children_nodes(SyntaxKind::Resource) {
                if let Some(inner) = resource.first_child_node() {
                    if inner.kind() == SyntaxKind::LocalVarDeclNoSemi {
                        self.check_local_var_decl(inner);
                    } else if inner.kind() == SyntaxKind::Expr {
                        self.infer_expr(inner);
                    }
                }
            }
        }
        if let Some(body) = node.child_node(SyntaxKind::Block) {
            self.check_block(&body);
        }
        self.pop_scope();
        for catch in node.children_nodes(SyntaxKind::CatchClause) {
            self.push_scope();
            if let Some(name) = catch.child_token(SyntaxKind::Ident) {
                let ty = catch
                    .child_node(SyntaxKind::TypeList)
                    .and_then(|list| list.child_node(SyntaxKind::TypeRef))
                    .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty));
                self.declare(name.text().to_string(), ty);
            }
            if let Some(body) = catch.child_node(SyntaxKind::Block) {
                self.check_block(&body);
            }
            self.pop_scope();
        }
        if let Some(finally) = node.child_node(SyntaxKind::FinallyClause) {
            if let Some(body) = finally.child_node(SyntaxKind::Block) {
                self.push_scope();
                self.check_block(&body);
                self.pop_scope();
            }
        }
    }

    fn check_switch(&mut self, node: &SyntaxNode) {
        if let Some(selector) = node.child_node(SyntaxKind::Expr) {
            self.infer_expr(&selector);
        }
        self.push_scope();
        for case in node.children_nodes(SyntaxKind::SwitchCase) {
            if let Some(label) = case.child_node(SyntaxKind::SwitchLabel) {
                for expr in label.children_nodes(SyntaxKind::ExprList) {
                    for item in expr.children_nodes(SyntaxKind::Expr) {
                        self.infer_expr(&item);
                    }
                }
            }
            for statement in case.children_nodes(SyntaxKind::Statement) {
                self.check_statement(&statement);
            }
        }
        self.pop_scope();
    }

    // ------------------------------------------------------------------
    // Expressions
    // ------------------------------------------------------------------

    fn infer_expr(&mut self, expr: &SyntaxNode) -> Ty {
        let node = if expr.kind() == SyntaxKind::Expr {
            expr.first_child_node().unwrap_or(expr)
        } else {
            expr
        };
        let ty = self.infer_expr_concrete(node);
        self.expression_types.push((node.range(), ty.clone()));
        ty
    }

    fn infer_expr_concrete(&mut self, node: &SyntaxNode) -> Ty {
        match node.kind() {
            SyntaxKind::LiteralExpr => self.infer_literal(node),
            SyntaxKind::NameExpr => self.infer_name(node),
            SyntaxKind::ThisExpr => self.current_class.clone().map_or(Ty::Unknown, Ty::Class),
            SyntaxKind::SuperExpr => {
                let super_name = self
                    .current_class
                    .as_ref()
                    .and_then(|name| self.classes.get(name))
                    .and_then(|info| info.super_name.clone());
                super_name.map_or(Ty::Unknown, Ty::Class)
            }
            SyntaxKind::ParenExpr => node
                .child_node(SyntaxKind::Expr)
                .map_or(Ty::Unknown, |inner| self.infer_expr(&inner)),
            SyntaxKind::BinaryExpr => self.infer_binary(node),
            SyntaxKind::UnaryExpr => self.infer_unary(node),
            SyntaxKind::PostfixExpr => node
                .child_node(SyntaxKind::Expr)
                .map_or(Ty::Unknown, |operand| self.infer_expr(&operand)),
            SyntaxKind::AssignmentExpr => self.infer_assignment(node),
            SyntaxKind::TernaryExpr => self.infer_ternary(node),
            SyntaxKind::CastExpr => node
                .child_node(SyntaxKind::TypeRef)
                .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty)),
            SyntaxKind::InstanceofExpr => {
                if let Some(value) = node.child_node(SyntaxKind::Expr) {
                    self.infer_expr(&value);
                }
                Ty::Boolean
            }
            SyntaxKind::FieldAccessExpr => self.infer_field_access(node),
            SyntaxKind::ArrayAccessExpr => self.infer_array_access(node),
            SyntaxKind::CallExpr => self.infer_call(node),
            SyntaxKind::NewExpr => node
                .child_node(SyntaxKind::TypeRef)
                .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty)),
            SyntaxKind::NewArrayExpr => {
                let element = node
                    .child_node(SyntaxKind::TypeRef)
                    .map_or(Ty::Unknown, |ty| self.resolve_type_ref_node(&ty));
                for dim in node.children_nodes(SyntaxKind::ArrayDim) {
                    if let Some(size) = dim.child_node(SyntaxKind::Expr) {
                        self.infer_expr(&size);
                    }
                }
                if let Some(init) = node.child_node(SyntaxKind::ArrayInit) {
                    self.infer_array_init(&init);
                }
                Ty::Array(Box::new(element))
            }
            SyntaxKind::ArrayInit => self.infer_array_init(node),
            SyntaxKind::LambdaExpr => self.infer_lambda(node),
            SyntaxKind::MethodRefExpr => Ty::Unknown,
            SyntaxKind::SwitchExpr => self.infer_switch_expr(node),
            _ => Ty::Unknown,
        }
    }

    fn infer_literal(&self, node: &SyntaxNode) -> Ty {
        let Some(literal) = node.child_node(SyntaxKind::Literal) else {
            return Ty::Unknown;
        };
        let Some(token) = literal.first_token() else {
            return Ty::Unknown;
        };
        match token.kind() {
            SyntaxKind::IntLiteral => Ty::Int,
            SyntaxKind::LongLiteral => Ty::Long,
            SyntaxKind::FloatLiteral => Ty::Float,
            SyntaxKind::DoubleLiteral => Ty::Double,
            SyntaxKind::CharLiteral => Ty::Char,
            SyntaxKind::StringLiteral => Ty::String,
            SyntaxKind::KwTrue | SyntaxKind::KwFalse => Ty::Boolean,
            SyntaxKind::KwNull => Ty::Null,
            _ => Ty::Unknown,
        }
    }

    fn infer_name(&self, node: &SyntaxNode) -> Ty {
        let Some(token) = node.child_token(SyntaxKind::Ident) else {
            return Ty::Unknown;
        };
        let name = token.text();
        if let Some(ty) = self.lookup_var(name) {
            return ty;
        }
        if matches!(
            name,
            "System"
                | "Math"
                | "String"
                | "Object"
                | "Integer"
                | "Long"
                | "Double"
                | "Float"
                | "Boolean"
                | "Character"
        ) {
            return Ty::Class(self.resolve_class_name(name));
        }
        if self.classes.contains_key(name) {
            return Ty::Class(name.to_string());
        }
        Ty::Unknown
    }

    fn infer_binary(&mut self, node: &SyntaxNode) -> Ty {
        let lhs = node.child_node(SyntaxKind::Expr);
        let rhs = node.children_nodes(SyntaxKind::Expr).into_iter().nth(1);
        let lhs_ty = lhs.as_ref().map_or(Ty::Unknown, |e| self.infer_expr(e));
        let rhs_ty = rhs.as_ref().map_or(Ty::Unknown, |e| self.infer_expr(e));
        let op = node
            .child_node(SyntaxKind::BinaryOp)
            .and_then(|op| op.first_token())
            .map(|token| token.text().to_string())
            .unwrap_or_default();
        match op.as_str() {
            "+" => {
                if lhs_ty == Ty::String || rhs_ty == Ty::String {
                    Ty::String
                } else {
                    numeric_result(&lhs_ty, &rhs_ty)
                }
            }
            "-" | "*" | "/" | "%" => numeric_result(&lhs_ty, &rhs_ty),
            "<<" | ">>" | ">>>" => {
                if lhs_ty.is_integral() || lhs_ty.is_unknown() {
                    lhs_ty
                } else {
                    Ty::Unknown
                }
            }
            "==" | "!=" | "<" | ">" | "<=" | ">=" | "&&" | "||" => Ty::Boolean,
            "&" | "|" | "^" => {
                if lhs_ty == Ty::Boolean || rhs_ty == Ty::Boolean {
                    Ty::Boolean
                } else {
                    numeric_result(&lhs_ty, &rhs_ty)
                }
            }
            _ => Ty::Unknown,
        }
    }

    fn infer_unary(&mut self, node: &SyntaxNode) -> Ty {
        let operand = node.child_node(SyntaxKind::Expr);
        let operand_ty = operand
            .as_ref()
            .map_or(Ty::Unknown, |operand| self.infer_expr(operand));
        let op = node
            .child_node(SyntaxKind::UnaryOp)
            .and_then(|op| op.first_token())
            .map(|token| token.text().to_string())
            .unwrap_or_default();
        match op.as_str() {
            "!" => Ty::Boolean,
            "+" | "-" | "~" => numeric_result(&operand_ty, &operand_ty),
            "++" | "--" => operand_ty,
            _ => operand_ty,
        }
    }

    fn infer_assignment(&mut self, node: &SyntaxNode) -> Ty {
        let exprs = node.children_nodes(SyntaxKind::Expr);
        let lhs = exprs.first();
        let rhs = exprs.get(1);
        let lhs_ty = lhs.as_ref().map_or(Ty::Unknown, |e| self.infer_expr(e));
        let rhs_ty = rhs.as_ref().map_or(Ty::Unknown, |e| self.infer_expr(e));
        if let Some(rhs_expr) = rhs {
            self.check_assignable(
                &lhs_ty,
                &rhs_ty,
                rhs_expr,
                "incompatible types in assignment",
            );
        }
        lhs_ty
    }

    fn infer_ternary(&mut self, node: &SyntaxNode) -> Ty {
        let exprs = node.children_nodes(SyntaxKind::Expr);
        if let Some(cond) = exprs.first() {
            self.check_condition(cond);
        }
        let then_ty = exprs
            .get(1)
            .map_or(Ty::Unknown, |expr| self.infer_expr(expr));
        let else_ty = exprs
            .get(2)
            .map_or(Ty::Unknown, |expr| self.infer_expr(expr));
        if then_ty == else_ty {
            return then_ty;
        }
        if then_ty == Ty::Null && else_ty.is_reference() {
            return else_ty;
        }
        if else_ty == Ty::Null && then_ty.is_reference() {
            return then_ty;
        }
        if then_ty.is_numeric() && else_ty.is_numeric() {
            return numeric_result(&then_ty, &else_ty);
        }
        if then_ty.is_unknown() {
            return else_ty;
        }
        if else_ty.is_unknown() {
            return then_ty;
        }
        Ty::Unknown
    }

    fn infer_field_access(&mut self, node: &SyntaxNode) -> Ty {
        let receiver_ty = node
            .child_node(SyntaxKind::Expr)
            .map_or(Ty::Unknown, |receiver| self.infer_expr(&receiver));
        let member = node
            .child_token(SyntaxKind::Ident)
            .map_or_else(String::new, |token| token.text().to_string());
        match &receiver_ty {
            Ty::Class(class) => self.resolve_field_type(class, &member),
            Ty::Array(_) => {
                if member == "length" {
                    Ty::Int
                } else {
                    Ty::Unknown
                }
            }
            Ty::String => string_method_return(&member, true),
            _ => Ty::Unknown,
        }
    }

    fn resolve_field_type(&self, class: &str, member: &str) -> Ty {
        let simple = class.rsplit('.').next().unwrap_or(class);
        match (simple, member) {
            ("System", "out") | ("System", "err") => Ty::Class("java.io.PrintStream".into()),
            ("System", "in") => Ty::Class("java.io.InputStream".into()),
            _ => self
                .classes
                .get(class)
                .or_else(|| self.classes.get(simple))
                .and_then(|info| info.fields.get(member).cloned())
                .unwrap_or(Ty::Unknown),
        }
    }

    fn infer_array_access(&mut self, node: &SyntaxNode) -> Ty {
        let array_ty = node
            .child_node(SyntaxKind::Expr)
            .map_or(Ty::Unknown, |array| self.infer_expr(&array));
        let exprs = node.children_nodes(SyntaxKind::Expr);
        if let Some(index) = exprs.get(1) {
            let index_ty = self.infer_expr(index);
            if index_ty.is_unknown() || index_ty.is_integral() {
                // valid
            } else {
                self.diagnostics.push(TypeError::new(
                    "E0004",
                    format!(
                        "incompatible types: {} cannot be converted to int",
                        index_ty
                    ),
                    index.range(),
                ));
            }
        }
        match array_ty {
            Ty::Array(element) => *element,
            _ => Ty::Unknown,
        }
    }

    fn infer_call(&mut self, node: &SyntaxNode) -> Ty {
        let Some(callee) = node.child_node(SyntaxKind::Expr) else {
            return Ty::Unknown;
        };
        let args = node
            .child_node(SyntaxKind::ArgList)
            .map_or_else(Vec::new, |args| {
                args.children_nodes(SyntaxKind::Expr)
                    .into_iter()
                    .map(|arg| (self.infer_expr(&arg), arg))
                    .collect::<Vec<_>>()
            });
        let callee_node = callee.first_child_node().unwrap_or(&callee);
        match callee_node.kind() {
            SyntaxKind::FieldAccessExpr => {
                let receiver_ty = callee_node
                    .child_node(SyntaxKind::Expr)
                    .map_or(Ty::Unknown, |receiver| self.infer_expr(&receiver));
                let member = callee_node
                    .child_token(SyntaxKind::Ident)
                    .map_or_else(String::new, |token| token.text().to_string());
                self.resolve_call_on_type(&receiver_ty, &member, &args, node)
            }
            SyntaxKind::NameExpr => {
                let name = callee_node
                    .child_token(SyntaxKind::Ident)
                    .map_or_else(String::new, |token| token.text().to_string());
                if let Some(class) = &self.current_class
                    && let Some(sig) = self.lookup_method(class, &name).cloned()
                {
                    self.check_call_args(&sig, &args, node);
                    return sig.return_ty;
                }
                if self.classes.contains_key(&name) {
                    return Ty::Class(name);
                }
                if name == "super" || name == "this" {
                    return self.current_class.clone().map_or(Ty::Unknown, Ty::Class);
                }
                Ty::Unknown
            }
            SyntaxKind::ThisExpr | SyntaxKind::SuperExpr => {
                self.current_class.clone().map_or(Ty::Unknown, Ty::Class)
            }
            _ => Ty::Unknown,
        }
    }

    fn resolve_call_on_type(
        &mut self,
        receiver: &Ty,
        member: &str,
        args: &[(Ty, SyntaxNode)],
        call: &SyntaxNode,
    ) -> Ty {
        match receiver {
            Ty::Class(class) => {
                let simple = class.rsplit('.').next().unwrap_or(class);
                if simple == "System" && (member == "out" || member == "err") {
                    return Ty::Class("java.io.PrintStream".into());
                }
                if simple == "PrintStream"
                    && matches!(member, "println" | "print" | "printf" | "format")
                {
                    return Ty::Void;
                }
                if simple == "Math" {
                    return match member {
                        "abs" | "max" | "min" | "round" | "floorDiv" | "floorMod" => args
                            .first()
                            .map_or(Ty::Unknown, |(ty, _)| numeric_result(ty, ty)),
                        "sqrt" | "pow" | "sin" | "cos" | "tan" | "floor" | "ceil" => Ty::Double,
                        "random" => Ty::Double,
                        _ => Ty::Unknown,
                    };
                }
                if simple == "String" {
                    return string_method_return(member, false);
                }
                if let Some(sig) = self.lookup_method(class, member).cloned() {
                    self.check_call_args(&sig, args, call);
                    return sig.return_ty;
                }
                Ty::Unknown
            }
            Ty::String => string_method_return(member, false),
            Ty::Array(_) => Ty::Unknown,
            _ => Ty::Unknown,
        }
    }

    fn check_call_args(&mut self, sig: &MethodSig, args: &[(Ty, SyntaxNode)], call: &SyntaxNode) {
        let non_varargs = sig
            .params
            .last()
            .is_some_and(|ty| matches!(ty, Ty::Array(_)));
        if !non_varargs && sig.params.len() != args.len() {
            self.diagnostics.push(TypeError::new(
                "E0005",
                format!(
                    "method `{}` expects {} arguments but {} were provided",
                    sig.name,
                    sig.params.len(),
                    args.len()
                ),
                call.range(),
            ));
            return;
        }
        for (index, (arg_ty, arg_node)) in args.iter().enumerate() {
            let Some(expected) = sig.params.get(index).or_else(|| sig.params.last()) else {
                continue;
            };
            if non_varargs && index >= sig.params.len() - 1 {
                continue;
            }
            self.check_assignable(
                expected,
                arg_ty,
                arg_node,
                "incompatible types in method invocation",
            );
        }
    }

    fn infer_array_init(&mut self, node: &SyntaxNode) -> Ty {
        let mut element_ty: Option<Ty> = None;
        if let Some(list) = node.child_node(SyntaxKind::ArrayInitList) {
            for element in list.children_nodes(SyntaxKind::ArrayInitElement) {
                if let Some(inner) = element.first_child_node() {
                    let ty = if inner.kind() == SyntaxKind::Expr {
                        self.infer_expr(inner)
                    } else if inner.kind() == SyntaxKind::ArrayInit {
                        self.infer_array_init(inner)
                    } else {
                        Ty::Unknown
                    };
                    if element_ty
                        .as_ref()
                        .is_none_or(|existing| existing == &Ty::Unknown)
                    {
                        element_ty = Some(ty);
                    }
                }
            }
        }
        Ty::Array(Box::new(element_ty.unwrap_or(Ty::Unknown)))
    }

    fn infer_lambda(&mut self, node: &SyntaxNode) -> Ty {
        self.push_scope();
        if let Some(params) = node.child_node(SyntaxKind::LambdaParams) {
            for param in params.children_nodes(SyntaxKind::Param) {
                self.declare_param(&param);
            }
            if let Some(name) = params.child_token(SyntaxKind::Ident) {
                self.declare(name.text().to_string(), Ty::Unknown);
            }
        }
        if let Some(body) = node.child_node(SyntaxKind::LambdaBody) {
            if let Some(block) = body.child_node(SyntaxKind::Block) {
                self.check_block(&block);
            } else if let Some(expr) = body.child_node(SyntaxKind::Expr) {
                self.infer_expr(&expr);
            }
        }
        self.pop_scope();
        Ty::Unknown
    }

    fn infer_switch_expr(&mut self, node: &SyntaxNode) -> Ty {
        if let Some(selector) = node.child_node(SyntaxKind::Expr) {
            self.infer_expr(&selector);
        }
        let mut result = Ty::Unknown;
        for case in node.children_nodes(SyntaxKind::SwitchExprCase) {
            if let Some(expr) = case.child_node(SyntaxKind::Expr) {
                let ty = self.infer_expr(&expr);
                if result == Ty::Unknown {
                    result = ty;
                } else if result != ty && result != Ty::Unknown {
                    if result.is_numeric() && ty.is_numeric() {
                        result = numeric_result(&result, &ty);
                    } else {
                        result = Ty::Unknown;
                    }
                }
            }
        }
        result
    }

    // ------------------------------------------------------------------
    // Type resolution
    // ------------------------------------------------------------------

    fn resolve_class_name(&self, name: &str) -> String {
        if name.contains('.') {
            return name.to_string();
        }
        if let Some(imported) = self.imports.get(name) {
            return imported.clone();
        }
        if matches!(
            name,
            "String" | "Object" | "Integer" | "Long" | "Double" | "Float" | "Boolean" | "Character"
        ) {
            return format!("java.lang.{name}");
        }
        if self.classes.contains_key(name) {
            return name.to_string();
        }
        for prefix in &self.wildcard_imports {
            if prefix.starts_with("java.lang") {
                return format!("{prefix}.{name}");
            }
        }
        name.to_string()
    }

    fn resolve_type_ref_node(&self, type_ref: &SyntaxNode) -> Ty {
        let node = if type_ref.kind() == SyntaxKind::TypeRef {
            type_ref.first_child_node().unwrap_or(type_ref)
        } else {
            type_ref
        };
        match node.kind() {
            SyntaxKind::PrimitiveType => {
                let text = node
                    .first_token()
                    .map_or_else(String::new, |token| token.text().to_string());
                match text.as_str() {
                    "byte" => Ty::Byte,
                    "short" => Ty::Short,
                    "char" => Ty::Char,
                    "int" => Ty::Int,
                    "long" => Ty::Long,
                    "float" => Ty::Float,
                    "double" => Ty::Double,
                    "boolean" => Ty::Boolean,
                    _ => Ty::Unknown,
                }
            }
            SyntaxKind::VoidType => Ty::Void,
            SyntaxKind::NamedType => {
                let name = node
                    .child_node(SyntaxKind::QualifiedName)
                    .map_or_else(String::new, |name| non_trivia_text(&name));
                if name == "String" || name == "java.lang.String" {
                    Ty::String
                } else if name == "var" {
                    Ty::Unknown
                } else {
                    Ty::Class(self.resolve_class_name(&name))
                }
            }
            SyntaxKind::ArrayType => {
                let element = node
                    .child_node(SyntaxKind::TypeRef)
                    .map_or(Ty::Unknown, |element| self.resolve_type_ref_node(&element));
                Ty::Array(Box::new(element))
            }
            _ => Ty::Unknown,
        }
    }

    fn is_subclass(&self, child: &str, parent: &str) -> bool {
        if parent == "java.lang.Object" || parent == "Object" {
            return child != "java.lang.Object" && child != "Object" || child == parent;
        }
        if child == parent {
            return true;
        }
        let mut current = Some(child.to_string());
        let mut guard = 0;
        while let Some(name) = current {
            guard += 1;
            if guard > 32 {
                return false;
            }
            let Some(info) = self.classes.get(&name) else {
                return false;
            };
            let Some(super_name) = &info.super_name else {
                return false;
            };
            if super_name == parent || super_name.rsplit('.').next() == parent.rsplit('.').next() {
                return true;
            }
            current = Some(super_name.clone());
        }
        false
    }

    fn check_assignable(
        &mut self,
        expected: &Ty,
        found: &Ty,
        expression: &SyntaxNode,
        context: &str,
    ) {
        if self.is_assignable(expected, found, expression) {
            return;
        }
        self.diagnostics.push(TypeError::new(
            "E0006",
            format!(
                "{context}: {} cannot be converted to {}",
                found.display_name(),
                expected.display_name()
            ),
            expression.range(),
        ));
    }

    fn is_assignable(&self, expected: &Ty, found: &Ty, expression: &SyntaxNode) -> bool {
        if expected.is_unknown() || found.is_unknown() {
            return true;
        }
        if expected == found {
            return true;
        }
        if *found == Ty::Null && expected.is_reference() && *expected != Ty::Null {
            return true;
        }
        if expected.is_numeric()
            && found.is_numeric()
            && let Some(expected_rank) = expected.numeric_rank()
            && let Some(found_rank) = found.numeric_rank()
        {
            if found_rank <= expected_rank {
                return true;
            }
            // An int literal may be assigned to byte/short/char.
            if *found == Ty::Int
                && matches!(expected, Ty::Byte | Ty::Short | Ty::Char)
                && is_int_literal(expression)
            {
                return true;
            }
        }
        // Primitive boxing/unboxing.
        if let (Ty::Class(name), primitive) = (expected, found)
            && matches!(
                (name.rsplit('.').next().unwrap_or(name), primitive),
                ("Integer", Ty::Int)
                    | ("Long", Ty::Long)
                    | ("Double", Ty::Double)
                    | ("Float", Ty::Float)
                    | ("Boolean", Ty::Boolean)
                    | ("Character", Ty::Char)
            )
        {
            return true;
        }
        if let (primitive, Ty::Class(name)) = (expected, found)
            && matches!(
                (name.rsplit('.').next().unwrap_or(name), primitive),
                ("Integer", Ty::Int)
                    | ("Long", Ty::Long)
                    | ("Double", Ty::Double)
                    | ("Float", Ty::Float)
                    | ("Boolean", Ty::Boolean)
                    | ("Character", Ty::Char)
            )
        {
            return true;
        }
        match (expected, found) {
            (Ty::String, Ty::String) => true,
            (Ty::Class(expected), Ty::Class(found)) => {
                let found_simple = found.rsplit('.').next().unwrap_or(found);
                let expected_simple = expected.rsplit('.').next().unwrap_or(expected);
                self.is_subclass(found_simple, expected_simple) || self.is_subclass(found, expected)
            }
            (Ty::Class(expected), Ty::String) => matches!(
                expected.rsplit('.').next().unwrap_or(expected),
                "Object" | "String" | "CharSequence" | "Comparable" | "Serializable"
            ),
            (Ty::Class(expected), Ty::Array(_)) => matches!(
                expected.rsplit('.').next().unwrap_or(expected),
                "Object" | "Cloneable" | "Serializable"
            ),
            (Ty::Array(expected), Ty::Array(found)) => {
                self.is_assignable(expected, found, expression)
            }
            _ => false,
        }
    }
}

fn collect_type_decls(node: &SyntaxNode, out: &mut Vec<SyntaxNode>) {
    for child in node.children() {
        if let Some(child_node) = child.as_node() {
            if child_node.kind() == SyntaxKind::TypeDecl {
                out.push(child_node.clone());
            }
            collect_type_decls(child_node, out);
        }
    }
}

fn non_trivia_text(node: &SyntaxNode) -> String {
    let mut text = String::new();
    for token in node.descendant_tokens() {
        if !token.kind().is_trivia() {
            text.push_str(token.text());
        }
    }
    text
}

fn numeric_result(left: &Ty, right: &Ty) -> Ty {
    if left.is_unknown() {
        return right.clone();
    }
    if right.is_unknown() {
        return left.clone();
    }
    if !left.is_numeric() || !right.is_numeric() {
        return Ty::Unknown;
    }
    let rank = left
        .numeric_rank()
        .unwrap_or(0)
        .max(right.numeric_rank().unwrap_or(0));
    match rank {
        1 => Ty::Byte,
        2 => {
            if *left == Ty::Char || *right == Ty::Char {
                Ty::Int
            } else {
                Ty::Short
            }
        }
        3 => Ty::Int,
        4 => Ty::Long,
        5 => Ty::Float,
        6 => Ty::Double,
        _ => Ty::Unknown,
    }
}

fn string_method_return(member: &str, field: bool) -> Ty {
    if field {
        return Ty::Unknown;
    }
    match member {
        "length" | "indexOf" | "lastIndexOf" | "compareTo" | "hashCode" => Ty::Int,
        "charAt" => Ty::Char,
        "isEmpty" | "equals" | "equalsIgnoreCase" | "contains" | "startsWith" | "endsWith" => {
            Ty::Boolean
        }
        "substring" | "toUpperCase" | "toLowerCase" | "trim" | "strip" | "replace" | "concat"
        | "toString" | "repeat" | "formatted" | "valueOf" => Ty::String,
        "getBytes" => Ty::Array(Box::new(Ty::Byte)),
        "toCharArray" => Ty::Array(Box::new(Ty::Char)),
        _ => Ty::Unknown,
    }
}

fn is_int_literal(expression: &SyntaxNode) -> bool {
    let concrete = if expression.kind() == SyntaxKind::Expr {
        expression.first_child_node().unwrap_or(expression)
    } else {
        expression
    };
    concrete.kind() == SyntaxKind::LiteralExpr
        && concrete
            .child_node(SyntaxKind::Literal)
            .and_then(|literal| literal.first_token())
            .is_some_and(|token| token.kind() == SyntaxKind::IntLiteral)
}

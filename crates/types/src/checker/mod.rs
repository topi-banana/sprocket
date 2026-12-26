use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use sprocket_cst::{SyntaxNode, TextRange};

use crate::diagnostic::{InferResult, TypeError};
use crate::ty::Ty;

mod calls;
mod collect;
mod constructs;
mod control;
mod declarations;
mod expressions;
mod resolution;
mod statements;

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

pub(crate) fn infer(root: &SyntaxNode) -> InferResult {
    let mut checker = Checker::new(root);
    checker.collect_imports_and_classes();
    checker.check_units();
    InferResult {
        diagnostics: checker.diagnostics,
        expression_types: checker.expression_types,
    }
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
}

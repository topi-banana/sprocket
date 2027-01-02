use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use sprocket_cst::{SyntaxKind, SyntaxNode, SyntaxToken, TextRange};

use super::builder::{Builder, annotations_from_node, child_node_ref, modifiers_from_node};
use super::{
    Modifiers, OccurrenceKind, Resolution, ScopeId, ScopeKind, Symbol, SymbolId, SymbolKind, Ty,
};

#[derive(Debug, Clone)]
struct Callable {
    symbol: Option<SymbolId>,
    external_name: Option<String>,
    name: String,
    return_ty: Ty,
    params: Vec<Ty>,
    is_varargs: bool,
}

impl Builder {
    pub(super) fn analyze_type_body(&mut self, index: usize) {
        let (file, body, type_scope, kind) = {
            let data = &self.types[index];
            (data.file, data.body.clone(), data.scope, data.kind)
        };
        let saved_file = self.current_file;
        let saved_scopes = self.scope_stack.clone();
        let saved_types = self.type_stack.clone();
        let saved_return = self.current_return.clone();

        self.current_file = file;
        self.type_stack = self.type_chain(index);
        self.scope_stack = self.scope_chain(type_scope);

        if kind == super::SymbolKind::Enum {
            if let Some(body) = body.as_ref() {
                if let Some(constants) = child_node_ref(body, SyntaxKind::EnumConstantList).cloned()
                {
                    for constant in constants.children() {
                        let Some(constant) = constant.as_node() else {
                            continue;
                        };
                        if constant.kind() != SyntaxKind::EnumConstant {
                            continue;
                        }
                        let args = constant
                            .child_node(SyntaxKind::ArgList)
                            .map(|args| self.infer_arg_list(&args))
                            .unwrap_or_default();
                        let _ = args;
                    }
                }
            }
        }

        if let Some(body) = body.as_ref() {
            for member in body.children() {
                let Some(member) = member.as_node() else {
                    continue;
                };
                if member.kind() != SyntaxKind::Member {
                    continue;
                }
                let Some(member_node) = member.first_child_node() else {
                    continue;
                };
                match member_node.kind() {
                    SyntaxKind::FieldDecl => {
                        self.analyze_field_initializer(member_node, type_scope);
                    }
                    SyntaxKind::InitializerBlock => {
                        if let Some(block) = member_node.child_node(SyntaxKind::Block) {
                            let owner = self.owner_for_scope(type_scope);
                            self.enter_scope(ScopeKind::Block, block.range(), owner);
                            self.analyze_block_contents(&block);
                            self.leave_scope();
                        }
                    }
                    SyntaxKind::MethodDecl | SyntaxKind::ConstructorDecl => {
                        self.analyze_method_body(member_node);
                    }
                    SyntaxKind::TypeDecl | SyntaxKind::EmptyDecl => {}
                    _ => {}
                }
            }
        }

        self.current_file = saved_file;
        self.scope_stack = saved_scopes;
        self.type_stack = saved_types;
        self.current_return = saved_return;
    }

    fn analyze_field_initializer(&mut self, member_node: &SyntaxNode, type_scope: ScopeId) {
        let Some(decls) = member_node.child_node(SyntaxKind::VarDeclList) else {
            return;
        };
        for declarator in decls.children_nodes(SyntaxKind::VarDeclarator) {
            let Some(init) = declarator.child_node(SyntaxKind::Expr) else {
                continue;
            };
            let name = declarator
                .child_token(SyntaxKind::Ident)
                .map(|token| token.text().to_string())
                .unwrap_or_default();
            let expected = self
                .scopes
                .get(type_scope.index())
                .map(|scope| scope.symbols.clone())
                .unwrap_or_default()
                .into_iter()
                .rev()
                .filter_map(|id| self.symbols.get(id.index()))
                .find(|symbol| symbol.name == name && symbol.kind == SymbolKind::Field)
                .map(|symbol| symbol.ty.clone())
                .unwrap_or(Ty::Unknown);
            let found = self.infer_expr(&init);
            self.check_assignable(
                &expected,
                &found,
                &init,
                "incompatible types in field initializer",
            );
        }
    }

    fn analyze_method_body(&mut self, node: &SyntaxNode) {
        let Some(symbol) = self
            .symbols
            .iter()
            .find(|symbol| {
                symbol.file == self.current_file
                    && symbol.declaration_range == node.range()
                    && matches!(symbol.kind, SymbolKind::Method | SymbolKind::Constructor)
            })
            .cloned()
        else {
            return;
        };
        let method_scope = self
            .method_scopes
            .get(&symbol.id)
            .copied()
            .unwrap_or(symbol.scope);
        self.scope_stack = self.scope_chain(method_scope);
        self.current_return = if symbol.kind == SymbolKind::Constructor {
            None
        } else {
            Some(symbol.ty.clone())
        };
        let Some(body) = node.child_node(SyntaxKind::Block) else {
            return;
        };
        self.analyze_block_contents(&body);
    }

    fn owner_for_scope(&self, scope: ScopeId) -> Option<SymbolId> {
        self.scopes.get(scope.index()).and_then(|scope| scope.owner)
    }

    fn current_owner(&self) -> Option<SymbolId> {
        for scope_id in self.scope_stack.iter().rev() {
            if let Some(owner) = self
                .scopes
                .get(scope_id.index())
                .and_then(|scope| scope.owner)
            {
                return Some(owner);
            }
        }
        None
    }

    fn enter_scope(
        &mut self,
        kind: ScopeKind,
        range: TextRange,
        owner: Option<SymbolId>,
    ) -> ScopeId {
        let parent = self.current_scope();
        let owner = owner.or_else(|| self.current_owner());
        let id = self.add_scope(Some(parent), kind, self.current_file, range, owner);
        self.scope_stack.push(id);
        id
    }

    fn leave_scope(&mut self) {
        if self.scope_stack.len() > 1 {
            self.scope_stack.pop();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn declare_local(
        &mut self,
        name_token: &SyntaxToken,
        kind: SymbolKind,
        ty: Ty,
        type_range: Option<TextRange>,
        declaration_range: TextRange,
        modifiers: Modifiers,
        annotations: Vec<String>,
    ) -> SymbolId {
        let scope = self.current_scope();
        let owner = self.current_owner();
        let symbol = Symbol {
            id: SymbolId(0),
            name: name_token.text().to_string(),
            kind,
            file: self.current_file,
            name_range: name_token.range(),
            declaration_range,
            scope,
            owner,
            ty,
            type_range,
            parameter_types: Vec::new(),
            is_varargs: false,
            modifiers,
            annotations,
        };
        self.add_symbol(symbol)
    }

    fn current_type_index(&self) -> Option<usize> {
        self.type_stack.last().copied()
    }

    fn current_class_ty(&self) -> Ty {
        self.current_type_index()
            .and_then(|index| self.symbols.get(self.types[index].symbol.index()))
            .map(|symbol| symbol.ty.clone())
            .unwrap_or(Ty::Unknown)
    }

    fn current_superclass_ty(&self) -> Ty {
        let Some(index) = self.current_type_index() else {
            return Ty::Unknown;
        };
        if let Some(superclass) = self.types[index].superclass.clone() {
            return superclass;
        }
        if let Some(internal) = self.symbols[self.types[index].symbol.index()]
            .ty
            .internal_name()
        {
            if let Some(info) = sprocket_jdk::class_info(internal) {
                if !info.super_name.is_empty() {
                    return ty_for_internal(info.super_name);
                }
            }
        }
        Ty::Unknown
    }

    fn lookup_value_symbol(&self, name: &str) -> Option<SymbolId> {
        for scope_id in self.scope_stack.iter().rev() {
            let scope = self.scopes.get(scope_id.index())?;
            for symbol_id in scope.symbols.iter().rev() {
                let symbol = self.symbols.get(symbol_id.index())?;
                if symbol.name == name
                    && matches!(
                        symbol.kind,
                        SymbolKind::LocalVariable
                            | SymbolKind::Parameter
                            | SymbolKind::Field
                            | SymbolKind::EnumConstant
                    )
                {
                    return Some(*symbol_id);
                }
            }
        }
        let index = self.current_type_index()?;
        self.lookup_workspace_field(index, name)
    }

    fn resolve_inherited_jdk_field(&self, name: &str) -> Option<(Ty, Resolution)> {
        let index = self.current_type_index()?;
        let mut owners: Vec<String> = Vec::new();
        for type_index in self.workspace_hierarchy(index) {
            let data = &self.types[type_index];
            if let Some(superclass) = data.superclass.as_ref().and_then(Ty::internal_name) {
                if sprocket_jdk::class_exists(superclass) {
                    owners.extend(self.jdk_hierarchy(superclass));
                }
            }
            for interface in &data.interfaces {
                if let Some(internal) = interface.internal_name() {
                    if sprocket_jdk::class_exists(internal) {
                        owners.extend(self.jdk_hierarchy(internal));
                    }
                }
            }
        }
        for owner in owners {
            if let Some(field) = sprocket_jdk::find_field(&owner, name) {
                return Some((
                    Ty::from_descriptor(field.desc),
                    Resolution::External {
                        name: format!("{}.{}", field.owner, field.name),
                    },
                ));
            }
        }
        None
    }

    fn lookup_type_symbol(&self, name: &str) -> Option<SymbolId> {
        for scope_id in self.scope_stack.iter().rev() {
            let scope = self.scopes.get(scope_id.index())?;
            for symbol_id in scope.symbols.iter().rev() {
                let symbol = self.symbols.get(symbol_id.index())?;
                if symbol.name == name
                    && (symbol.kind.is_type() || symbol.kind == SymbolKind::TypeParameter)
                {
                    return Some(*symbol_id);
                }
            }
        }
        None
    }

    fn resolve_simple_value_ty(&self, name: &str) -> Option<(Ty, Resolution)> {
        if let Some(id) = self.lookup_type_symbol(name) {
            let symbol = self.symbols.get(id.index())?;
            return Some((symbol.ty.clone(), Resolution::Symbol(id)));
        }
        let (ty, resolution) = self.resolve_named_type(name);
        if matches!(resolution, Resolution::Unresolved) {
            return None;
        }
        Some((ty, resolution))
    }

    fn resolve_static_field(&self, name: &str) -> Option<(Ty, Resolution)> {
        let file = self.files.get(self.current_file.index())?;
        if let Some(owner) = file.static_imports.get(name) {
            if let Some(resolved) = self.resolve_field_on_internal(owner, name) {
                return Some(resolved);
            }
        }
        for owner in &file.static_wildcard_imports {
            if let Some(resolved) = self.resolve_field_on_internal(owner, name) {
                return Some(resolved);
            }
        }
        None
    }

    fn resolve_static_method_candidates(&self, name: &str) -> Vec<Callable> {
        let Some(file) = self.files.get(self.current_file.index()) else {
            return Vec::new();
        };
        let mut result = Vec::new();
        if let Some(owner) = file.static_imports.get(name) {
            result.extend(self.lookup_methods_on_internal(owner, name));
        }
        for owner in &file.static_wildcard_imports {
            result.extend(self.lookup_methods_on_internal(owner, name));
        }
        result
    }

    fn resolve_field_on_internal(&self, internal: &str, member: &str) -> Option<(Ty, Resolution)> {
        if let Some(index) = self.workspace_type_index(internal) {
            if let Some(symbol_id) = self.lookup_workspace_field(index, member) {
                let symbol = self.symbols.get(symbol_id.index())?;
                return Some((symbol.ty.clone(), Resolution::Symbol(symbol_id)));
            }
        }
        if let Some(field) = sprocket_jdk::find_field_in_hierarchy(internal, member) {
            return Some((
                Ty::from_descriptor(field.desc),
                Resolution::External {
                    name: format!("{}.{}", field.owner, field.name),
                },
            ));
        }
        None
    }

    fn workspace_type_index(&self, internal: &str) -> Option<usize> {
        if let Some(index) = self.types_by_internal.get(internal) {
            return Some(*index);
        }
        let simple = internal.rsplit(['/', '$']).next().unwrap_or(internal);
        let candidates = self.types_by_simple.get(simple)?;
        if candidates.len() == 1 {
            candidates.first().copied()
        } else {
            None
        }
    }

    fn lookup_workspace_field(&self, start: usize, member: &str) -> Option<SymbolId> {
        let mut stack = vec![start];
        let mut visited = Vec::new();
        while let Some(index) = stack.pop() {
            if visited.contains(&index) {
                continue;
            }
            visited.push(index);
            let data = self.types.get(index)?;
            if let Some(symbol) = data.fields.get(member) {
                return Some(*symbol);
            }
            if let Some(parent) = data.parent_type {
                stack.push(parent);
            }
            if let Some(superclass) = data.superclass.as_ref().and_then(Ty::internal_name) {
                if let Some(parent) = self.workspace_type_index(superclass) {
                    stack.push(parent);
                }
            }
            for interface in &data.interfaces {
                if let Some(name) = interface.internal_name() {
                    if let Some(parent) = self.workspace_type_index(name) {
                        stack.push(parent);
                    }
                }
            }
        }
        None
    }

    fn workspace_hierarchy(&self, start: usize) -> Vec<usize> {
        let mut result = Vec::new();
        let mut stack = vec![start];
        while let Some(index) = stack.pop() {
            if result.contains(&index) {
                continue;
            }
            result.push(index);
            let Some(data) = self.types.get(index) else {
                continue;
            };
            if let Some(parent) = data.parent_type {
                stack.push(parent);
            }
            if let Some(superclass) = data.superclass.as_ref().and_then(Ty::internal_name) {
                if let Some(parent) = self.workspace_type_index(superclass) {
                    stack.push(parent);
                }
            }
            for interface in &data.interfaces {
                if let Some(name) = interface.internal_name() {
                    if let Some(parent) = self.workspace_type_index(name) {
                        stack.push(parent);
                    }
                }
            }
        }
        result
    }

    fn lookup_workspace_method_candidates(&self, start: usize, name: &str) -> Vec<Callable> {
        let mut result = Vec::new();
        for index in self.workspace_hierarchy(start) {
            let Some(symbols) = self.types[index].methods.get(name) else {
                continue;
            };
            for id in symbols {
                let Some(symbol) = self.symbols.get(id.index()) else {
                    continue;
                };
                result.push(Callable {
                    symbol: Some(*id),
                    external_name: None,
                    name: symbol.name.clone(),
                    return_ty: symbol.ty.clone(),
                    params: symbol.parameter_types.clone(),
                    is_varargs: symbol.is_varargs,
                });
            }
        }
        result
    }

    fn lookup_workspace_constructor_candidates(&self, index: usize) -> Vec<Callable> {
        let mut result = Vec::new();
        if let Some(symbols) = self.types.get(index).map(|data| data.constructors.clone()) {
            for id in symbols {
                let Some(symbol) = self.symbols.get(id.index()) else {
                    continue;
                };
                result.push(Callable {
                    symbol: Some(id),
                    external_name: None,
                    name: symbol.name.clone(),
                    return_ty: symbol.ty.clone(),
                    params: symbol.parameter_types.clone(),
                    is_varargs: symbol.is_varargs,
                });
            }
        }
        result
    }

    fn jdk_hierarchy(&self, start: &str) -> Vec<String> {
        let mut result = Vec::new();
        let mut stack = vec![start.to_string()];
        while let Some(current) = stack.pop() {
            if result.contains(&current) {
                continue;
            }
            result.push(current.clone());
            let Some(info) = sprocket_jdk::class_info(&current) else {
                continue;
            };
            if !info.super_name.is_empty() {
                stack.push(info.super_name.to_string());
            }
            for interface in info.interfaces {
                stack.push((*interface).to_string());
            }
        }
        result
    }

    fn lookup_jdk_method_candidates(&self, internal: &str, name: &str) -> Vec<Callable> {
        let mut result = Vec::new();
        for owner in self.jdk_hierarchy(internal) {
            for sig in sprocket_jdk::methods_named(&owner, name) {
                let params = sprocket_semantic_params(sig.params);
                result.push(Callable {
                    symbol: None,
                    external_name: Some(format!("{owner}.{name}")),
                    name: sig.name.to_string(),
                    return_ty: Ty::from_descriptor(sig.ret),
                    params,
                    is_varargs: sig.is_varargs,
                });
            }
            if internal == "java/lang/String" && name.is_empty() {
                break;
            }
        }
        result
    }

    fn lookup_methods_on_internal(&self, internal: &str, name: &str) -> Vec<Callable> {
        if let Some(index) = self.workspace_type_index(internal) {
            let candidates = self.lookup_workspace_method_candidates(index, name);
            if !candidates.is_empty() {
                return candidates;
            }
        }
        self.lookup_jdk_method_candidates(internal, name)
    }

    fn select_callable(
        &self,
        candidates: Vec<Callable>,
        args: &[(Ty, SyntaxNode)],
    ) -> Option<Callable> {
        if candidates.is_empty() {
            return None;
        }
        let mut exact: Vec<(u32, usize, &Callable)> = Vec::new();
        let mut arity_fail: Option<&Callable> = None;
        for candidate in &candidates {
            let Some(arity_ok) = callable_arity_ok(candidate, args.len()) else {
                if arity_fail.is_none() {
                    arity_fail = Some(candidate);
                }
                continue;
            };
            if !arity_ok {
                if arity_fail.is_none() {
                    arity_fail = Some(candidate);
                }
                continue;
            }
            let mut score = 0u32;
            if candidate.is_varargs && args.len() != candidate.params.len() {
                score += 100;
            }
            let mut index = 0usize;
            while index < args.len() {
                if let Some(expected) = expected_param_type(candidate, index, &args[index].0) {
                    if !self.is_assignable(&expected, &args[index].0, Some(&args[index].1)) {
                        score += 10;
                    }
                    if expected != args[index].0 {
                        score += 1;
                    }
                }
                index += 1;
            }
            exact.push((score, exact.len(), candidate));
        }
        if let Some((_, _, best)) = exact
            .iter()
            .min_by(|left, right| left.0.cmp(&right.0).then(left.1.cmp(&right.1)))
        {
            return Some((*best).clone());
        }
        arity_fail.cloned().or_else(|| candidates.first().cloned())
    }

    fn check_callable_args(
        &mut self,
        candidate: &Callable,
        args: &[(Ty, SyntaxNode)],
        call: &SyntaxNode,
    ) {
        let Some(arity_ok) = callable_arity_ok(candidate, args.len()) else {
            return;
        };
        if !arity_ok {
            let expected = if candidate.is_varargs {
                candidate.params.len().saturating_sub(1)
            } else {
                candidate.params.len()
            };
            let message = if candidate.is_varargs {
                format!(
                    "method `{}` expects at least {} arguments but {} were provided",
                    candidate.name,
                    expected,
                    args.len()
                )
            } else {
                format!(
                    "method `{}` expects {} arguments but {} were provided",
                    candidate.name,
                    expected,
                    args.len()
                )
            };
            self.emit_diagnostic("E0005", message, call.range());
            return;
        }
        for (index, (arg_ty, arg_node)) in args.iter().enumerate() {
            let Some(expected) = expected_param_type(candidate, index, arg_ty) else {
                continue;
            };
            self.check_assignable(
                &expected,
                arg_ty,
                arg_node,
                "incompatible types in method invocation",
            );
        }
    }

    fn infer_expr(&mut self, expr: &SyntaxNode) -> Ty {
        let node = if expr.kind() == SyntaxKind::Expr {
            expr.first_child_node().unwrap_or(expr).clone()
        } else {
            expr.clone()
        };
        let ty = self.infer_expr_concrete(&node);
        self.record_expression_type(node.range(), ty.clone());
        ty
    }

    fn infer_expr_concrete(&mut self, node: &SyntaxNode) -> Ty {
        match node.kind() {
            SyntaxKind::LiteralExpr => self.infer_literal(node),
            SyntaxKind::NameExpr => self.infer_name(node),
            SyntaxKind::ThisExpr => self.current_class_ty(),
            SyntaxKind::SuperExpr => self.current_superclass_ty(),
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
            SyntaxKind::CastExpr => {
                let ty = node
                    .child_node(SyntaxKind::TypeRef)
                    .map_or(Ty::Unknown, |type_ref| self.resolve_type_ref(&type_ref));
                if let Some(operand) = node.child_node(SyntaxKind::Expr) {
                    self.infer_expr(&operand);
                }
                ty
            }
            SyntaxKind::InstanceofExpr => {
                if let Some(value) = node.child_node(SyntaxKind::Expr) {
                    self.infer_expr(&value);
                }
                if let Some(type_ref) = node.child_node(SyntaxKind::TypeRef) {
                    self.resolve_type_ref(&type_ref);
                }
                Ty::Boolean
            }
            SyntaxKind::FieldAccessExpr => self.infer_field_access(node),
            SyntaxKind::ArrayAccessExpr => self.infer_array_access(node),
            SyntaxKind::CallExpr => self.infer_call(node),
            SyntaxKind::NewExpr => self.infer_new(node),
            SyntaxKind::NewArrayExpr => self.infer_new_array(node),
            SyntaxKind::ArrayInit => self.infer_array_init(node),
            SyntaxKind::LambdaExpr => self.infer_lambda(node),
            SyntaxKind::MethodRefExpr => self.infer_method_ref(node),
            SyntaxKind::ClassLiteralExpr => {
                if let Some(type_ref) = node.child_node(SyntaxKind::TypeRef) {
                    self.resolve_type_ref(&type_ref);
                }
                ty_for_internal("java/lang/Class")
            }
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

    fn infer_name(&mut self, node: &SyntaxNode) -> Ty {
        let Some(token) = node.child_token(SyntaxKind::Ident) else {
            return Ty::Unknown;
        };
        let name = token.text().to_string();
        let range = token.range();
        if let Some(symbol_id) = self.lookup_value_symbol(&name) {
            let ty = self
                .symbols
                .get(symbol_id.index())
                .map(|symbol| symbol.ty.clone())
                .unwrap_or(Ty::Unknown);
            self.record_occurrence(
                range,
                OccurrenceKind::Reference,
                Resolution::Symbol(symbol_id),
                ty.clone(),
            );
            return ty;
        }
        if let Some((ty, resolution)) = self.resolve_inherited_jdk_field(&name) {
            self.record_occurrence(range, OccurrenceKind::Reference, resolution, ty.clone());
            return ty;
        }
        if let Some((ty, resolution)) = self.resolve_static_field(&name) {
            self.record_occurrence(range, OccurrenceKind::FieldAccess, resolution, ty.clone());
            return ty;
        }
        if let Some((ty, resolution)) = self.resolve_simple_value_ty(&name) {
            self.record_occurrence(range, OccurrenceKind::Reference, resolution, ty.clone());
            return ty;
        }
        self.record_occurrence(
            range,
            OccurrenceKind::Reference,
            Resolution::Unresolved,
            Ty::Unknown,
        );
        Ty::Unknown
    }

    fn infer_binary(&mut self, node: &SyntaxNode) -> Ty {
        let lhs = node.child_node(SyntaxKind::Expr);
        let rhs = node.children_nodes(SyntaxKind::Expr).into_iter().nth(1);
        let lhs_ty = lhs
            .as_ref()
            .map_or(Ty::Unknown, |expr| self.infer_expr(expr));
        let rhs_ty = rhs
            .as_ref()
            .map_or(Ty::Unknown, |expr| self.infer_expr(expr));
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
        let lhs_ty = lhs
            .as_ref()
            .map_or(Ty::Unknown, |expr| self.infer_expr(expr));
        let rhs_ty = rhs
            .as_ref()
            .map_or(Ty::Unknown, |expr| self.infer_expr(expr));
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
        let Some(member_token) = node.child_token(SyntaxKind::Ident) else {
            return Ty::Unknown;
        };
        let member = member_token.text().to_string();
        let (ty, resolution) = self.resolve_field_on_ty(&receiver_ty, &member);
        self.record_occurrence(
            member_token.range(),
            OccurrenceKind::FieldAccess,
            resolution,
            ty.clone(),
        );
        ty
    }

    fn resolve_field_on_ty(&self, receiver: &Ty, member: &str) -> (Ty, Resolution) {
        if let Ty::Array(_) = receiver {
            if member == "length" {
                return (Ty::Int, Resolution::Builtin);
            }
            return (Ty::Unknown, Resolution::Unresolved);
        }
        let Some(internal) = receiver.internal_name() else {
            return (Ty::Unknown, Resolution::Unresolved);
        };
        self.resolve_field_on_internal(internal, member)
            .unwrap_or((Ty::Unknown, Resolution::Unresolved))
    }

    fn infer_array_access(&mut self, node: &SyntaxNode) -> Ty {
        let array_ty = node
            .child_node(SyntaxKind::Expr)
            .map_or(Ty::Unknown, |array| self.infer_expr(&array));
        let exprs = node.children_nodes(SyntaxKind::Expr);
        if let Some(index) = exprs.get(1) {
            let index_ty = self.infer_expr(index);
            if !index_ty.is_unknown() && !index_ty.is_integral() {
                self.emit_diagnostic(
                    "E0004",
                    format!(
                        "incompatible types: {} cannot be converted to int",
                        index_ty.display_name()
                    ),
                    index.range(),
                );
            }
        }
        match array_ty {
            Ty::Array(element) => *element,
            _ => Ty::Unknown,
        }
    }

    fn infer_arg_list(&mut self, args: &SyntaxNode) -> Vec<(Ty, SyntaxNode)> {
        args.children_nodes(SyntaxKind::Expr)
            .into_iter()
            .map(|arg| {
                let ty = self.infer_expr(&arg);
                (ty, arg)
            })
            .collect()
    }

    fn infer_call(&mut self, node: &SyntaxNode) -> Ty {
        let Some(callee) = node.child_node(SyntaxKind::Expr) else {
            return Ty::Unknown;
        };
        let callee_node = callee.first_child_node().unwrap_or(&callee).clone();
        if callee_node.kind() == SyntaxKind::CallExpr {
            return Ty::Unknown;
        }
        let args = node
            .child_node(SyntaxKind::ArgList)
            .map(|args| self.infer_arg_list(&args))
            .unwrap_or_default();

        match callee_node.kind() {
            SyntaxKind::NameExpr => {
                let Some(token) = callee_node.child_token(SyntaxKind::Ident) else {
                    return Ty::Unknown;
                };
                let name = token.text().to_string();
                let mut candidates = Vec::new();
                if let Some(index) = self.current_type_index() {
                    candidates.extend(self.lookup_workspace_method_candidates(index, &name));
                }
                if candidates.is_empty() {
                    candidates.extend(self.resolve_static_method_candidates(&name));
                }
                let Some(candidate) = self.select_callable(candidates, &args) else {
                    self.record_occurrence(
                        token.range(),
                        OccurrenceKind::Call,
                        Resolution::Unresolved,
                        Ty::Unknown,
                    );
                    return Ty::Unknown;
                };
                let resolution = candidate_resolution(&candidate);
                self.record_occurrence(
                    token.range(),
                    OccurrenceKind::Call,
                    resolution,
                    candidate.return_ty.clone(),
                );
                self.check_callable_args(&candidate, &args, node);
                candidate.return_ty
            }
            SyntaxKind::FieldAccessExpr => {
                let receiver_ty = callee_node
                    .child_node(SyntaxKind::Expr)
                    .map_or(Ty::Unknown, |receiver| self.infer_expr(&receiver));
                let Some(member_token) = callee_node.child_token(SyntaxKind::Ident) else {
                    return Ty::Unknown;
                };
                let member = member_token.text().to_string();
                let candidates = self.method_candidates_on_ty(&receiver_ty, &member);
                let Some(candidate) = self.select_callable(candidates, &args) else {
                    self.record_occurrence(
                        member_token.range(),
                        OccurrenceKind::Call,
                        Resolution::Unresolved,
                        Ty::Unknown,
                    );
                    return Ty::Unknown;
                };
                let resolution = candidate_resolution(&candidate);
                self.record_occurrence(
                    member_token.range(),
                    OccurrenceKind::Call,
                    resolution,
                    candidate.return_ty.clone(),
                );
                self.check_callable_args(&candidate, &args, node);
                candidate.return_ty
            }
            SyntaxKind::ThisExpr | SyntaxKind::SuperExpr => {
                let is_super = callee_node.kind() == SyntaxKind::SuperExpr;
                let token = callee_node.first_token();
                let constructor_ty = if is_super {
                    self.current_superclass_ty()
                } else {
                    self.current_class_ty()
                };
                let index = constructor_ty
                    .internal_name()
                    .and_then(|internal| self.workspace_type_index(internal));
                let candidates = index
                    .map(|index| self.lookup_workspace_constructor_candidates(index))
                    .unwrap_or_default();
                if !candidates.is_empty() {
                    if let Some(candidate) = self.select_callable(candidates, &args) {
                        let resolution = candidate_resolution(&candidate);
                        if let Some(token) = token {
                            self.record_occurrence(
                                token.range(),
                                OccurrenceKind::Call,
                                resolution,
                                Ty::Void,
                            );
                        }
                        self.check_callable_args(&candidate, &args, node);
                    }
                } else if let Some(token) = token {
                    self.record_occurrence(
                        token.range(),
                        OccurrenceKind::Call,
                        Resolution::Builtin,
                        Ty::Void,
                    );
                }
                Ty::Void
            }
            _ => Ty::Unknown,
        }
    }

    fn method_candidates_on_ty(&self, receiver: &Ty, name: &str) -> Vec<Callable> {
        let Some(internal) = receiver.internal_name() else {
            return Vec::new();
        };
        self.lookup_methods_on_internal(internal, name)
    }

    fn infer_new(&mut self, node: &SyntaxNode) -> Ty {
        let ty = node
            .child_node(SyntaxKind::TypeRef)
            .map_or(Ty::Unknown, |type_ref| self.resolve_type_ref(&type_ref));
        let args = node
            .child_node(SyntaxKind::ArgList)
            .map(|args| self.infer_arg_list(&args))
            .unwrap_or_default();
        if let Some(internal) = ty.internal_name() {
            if let Some(index) = self.workspace_type_index(internal) {
                let candidates = self.lookup_workspace_constructor_candidates(index);
                if !candidates.is_empty() {
                    if let Some(candidate) = self.select_callable(candidates, &args) {
                        self.check_callable_args(&candidate, &args, node);
                    }
                }
            }
        }
        ty
    }

    fn infer_new_array(&mut self, node: &SyntaxNode) -> Ty {
        let element = node
            .child_node(SyntaxKind::TypeRef)
            .map_or(Ty::Unknown, |type_ref| self.resolve_type_ref(&type_ref));
        for dim in node.children_nodes(SyntaxKind::ArrayDim) {
            if let Some(size) = dim.child_node(SyntaxKind::Expr) {
                self.infer_expr(&size);
            }
        }
        if let Some(init) = node.child_node(SyntaxKind::ArrayInit) {
            self.infer_array_init(&init);
        }
        let mut ty = element;
        let dims = node.children_nodes(SyntaxKind::ArrayDim).len().max(1);
        for _ in 0..dims {
            ty = Ty::Array(Box::new(ty));
        }
        ty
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
        let owner = self.current_owner();
        self.enter_scope(ScopeKind::Lambda, node.range(), owner);
        if let Some(params) = node.child_node(SyntaxKind::LambdaParams) {
            let params_node = params;
            if let Some(name) = params_node.child_token(SyntaxKind::Ident) {
                self.declare_local(
                    &name,
                    SymbolKind::Parameter,
                    Ty::Unknown,
                    None,
                    params_node.range(),
                    Modifiers::default(),
                    Vec::new(),
                );
            }
            for param in params_node.children_nodes(SyntaxKind::Param) {
                let ty = self.resolve_param_type(&param);
                if let Some(name) = param.child_token(SyntaxKind::Ident) {
                    let type_range = param
                        .child_node(SyntaxKind::TypeRef)
                        .map(|node| node.range());
                    self.declare_local(
                        &name,
                        SymbolKind::Parameter,
                        ty,
                        type_range,
                        param.range(),
                        modifiers_from_node(&param),
                        annotations_from_node(&param),
                    );
                }
            }
        }
        if let Some(body) = node.child_node(SyntaxKind::LambdaBody) {
            if let Some(block) = body.child_node(SyntaxKind::Block) {
                self.analyze_block_contents(&block);
            } else if let Some(expr) = body.child_node(SyntaxKind::Expr) {
                self.infer_expr(&expr);
            }
        }
        self.leave_scope();
        Ty::Unknown
    }

    fn infer_method_ref(&mut self, node: &SyntaxNode) -> Ty {
        if let Some(receiver) = node.child_node(SyntaxKind::Expr) {
            self.infer_expr(&receiver);
        }
        if let Some(type_args) = node.child_node(SyntaxKind::TypeArgs) {
            self.resolve_type_arg_walk(&type_args);
        }
        Ty::Unknown
    }

    fn resolve_type_arg_walk(&mut self, node: &SyntaxNode) {
        for child in node.children() {
            let Some(child) = child.as_node() else {
                continue;
            };
            if child.kind() == SyntaxKind::TypeRef {
                self.resolve_type_ref(child);
            } else {
                self.resolve_type_arg_walk(child);
            }
        }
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
                } else if result != ty {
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

    fn check_condition(&mut self, expr: &SyntaxNode) {
        let ty = self.infer_expr(expr);
        if !ty.is_unknown() && !ty.is_boolean() {
            self.emit_diagnostic(
                "E0001",
                format!(
                    "incompatible types: {} cannot be converted to boolean",
                    ty.display_name()
                ),
                expr.range(),
            );
        }
    }

    fn check_assignable(
        &mut self,
        expected: &Ty,
        found: &Ty,
        expression: &SyntaxNode,
        context: &str,
    ) {
        if self.is_assignable(expected, found, Some(expression)) {
            return;
        }
        self.emit_diagnostic(
            "E0006",
            format!(
                "{context}: {} cannot be converted to {}",
                found.display_name(),
                expected.display_name()
            ),
            expression.range(),
        );
    }

    fn is_assignable(&self, expected: &Ty, found: &Ty, expression: Option<&SyntaxNode>) -> bool {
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
            && let (Some(expected_rank), Some(found_rank)) =
                (expected.numeric_rank(), found.numeric_rank())
        {
            if found_rank <= expected_rank {
                return true;
            }
            if *found == Ty::Int
                && matches!(expected, Ty::Byte | Ty::Short | Ty::Char)
                && expression.is_some_and(is_int_literal)
            {
                return true;
            }
        }
        if let (Some(expected_name), Some(found_name)) =
            (expected.internal_name(), found.internal_name())
        {
            if let (Some(reference), Some(primitive)) =
                (class_to_primitive(expected_name), primitive_of(found))
            {
                return reference == primitive;
            }
            if let (Some(primitive), Some(reference)) =
                (primitive_of(expected), class_to_primitive(found_name))
            {
                return primitive == reference;
            }
        }
        if let (Some(expected_name), Some(found_name)) =
            (expected.internal_name(), found.internal_name())
        {
            return self.is_subtype_internal(found_name, expected_name);
        }
        match (expected, found) {
            (Ty::Class(name), Ty::Array(_)) => {
                matches!(
                    simple_class_name(name),
                    "Object" | "Cloneable" | "Serializable"
                )
            }
            (Ty::Array(expected), Ty::Array(found)) => {
                if expected == found {
                    true
                } else if is_reference_or_unknown(expected) && is_reference_or_unknown(found) {
                    self.is_assignable(expected, found, expression)
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    fn is_subtype_internal(&self, found: &str, expected: &str) -> bool {
        if found == expected {
            return true;
        }
        let found_known =
            self.types_by_internal.contains_key(found) || sprocket_jdk::class_exists(found);
        let expected_known =
            self.types_by_internal.contains_key(expected) || sprocket_jdk::class_exists(expected);
        if !found_known || !expected_known {
            return true;
        }
        let mut stack = vec![found.to_string()];
        let mut visited: Vec<String> = Vec::new();
        while let Some(current) = stack.pop() {
            if current == expected {
                return true;
            }
            if visited.iter().any(|entry| entry == &current) {
                continue;
            }
            visited.push(current.clone());
            if let Some(index) = self.types_by_internal.get(&current) {
                let data = &self.types[*index];
                if let Some(superclass) = data.superclass.as_ref().and_then(Ty::internal_name) {
                    stack.push(superclass.to_string());
                }
                for interface in &data.interfaces {
                    if let Some(name) = interface.internal_name() {
                        stack.push(name.to_string());
                    }
                }
            } else if let Some(info) = sprocket_jdk::class_info(&current) {
                if !info.super_name.is_empty() {
                    stack.push(info.super_name.to_string());
                }
                for interface in info.interfaces {
                    stack.push((*interface).to_string());
                }
            }
        }
        expected == "java/lang/Object"
    }

    fn analyze_block_contents(&mut self, block: &SyntaxNode) {
        for statement in block.children_nodes(SyntaxKind::Statement) {
            self.analyze_statement(&statement);
        }
    }

    fn analyze_statement(&mut self, statement: &SyntaxNode) {
        let Some(node) = statement.first_child_node().cloned() else {
            return;
        };
        match node.kind() {
            SyntaxKind::Block => {
                let owner = self.current_owner();
                self.enter_scope(ScopeKind::Block, node.range(), owner);
                self.analyze_block_contents(&node);
                self.leave_scope();
            }
            SyntaxKind::LocalVarDeclStmt | SyntaxKind::LocalVarDeclNoSemi => {
                self.analyze_local_var_decl(&node);
            }
            SyntaxKind::ExprStmt => {
                if let Some(expr) = node.child_node(SyntaxKind::Expr) {
                    self.infer_expr(&expr);
                }
            }
            SyntaxKind::IfStmt => self.analyze_if(&node),
            SyntaxKind::WhileStmt => self.analyze_while(&node),
            SyntaxKind::DoWhileStmt => self.analyze_do_while(&node),
            SyntaxKind::ForStmt => self.analyze_for(&node),
            SyntaxKind::EnhancedForStmt => self.analyze_enhanced_for(&node),
            SyntaxKind::ReturnStmt => self.analyze_return(&node),
            SyntaxKind::ThrowStmt => {
                if let Some(expr) = node.child_node(SyntaxKind::Expr) {
                    self.infer_expr(&expr);
                }
            }
            SyntaxKind::TryStmt => self.analyze_try(&node),
            SyntaxKind::SwitchStmt => self.analyze_switch(&node),
            SyntaxKind::SynchronizedStmt => {
                if let Some(expr) = node.child_node(SyntaxKind::Expr) {
                    self.infer_expr(&expr);
                }
                if let Some(body) = node.child_node(SyntaxKind::Block) {
                    let owner = self.current_owner();
                    self.enter_scope(ScopeKind::Block, body.range(), owner);
                    self.analyze_block_contents(&body);
                    self.leave_scope();
                }
            }
            SyntaxKind::AssertStmt => {
                for expr in node.children_nodes(SyntaxKind::Expr) {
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
                    self.analyze_statement(&child);
                }
            }
            _ => {}
        }
    }

    fn analyze_local_var_decl(&mut self, node: &SyntaxNode) {
        let type_ref = node.child_node(SyntaxKind::TypeRef);
        let is_var = type_ref
            .as_ref()
            .is_some_and(|ty| non_trivia_text(ty) == "var");
        let declared = type_ref
            .as_ref()
            .map_or(Ty::Unknown, |type_ref| self.resolve_type_ref(type_ref));
        let type_range = type_ref.as_ref().map(SyntaxNode::range);
        let modifiers = modifiers_from_node(node);
        let Some(decls) = node.child_node(SyntaxKind::VarDeclList) else {
            return;
        };
        for declarator in decls.children_nodes(SyntaxKind::VarDeclarator) {
            let init = declarator.child_node(SyntaxKind::Expr);
            let mut ty = declared.clone();
            if let Some(init) = init.as_ref() {
                let init_ty = self.infer_expr(init);
                if is_var {
                    ty = init_ty;
                } else {
                    self.check_assignable(
                        &declared,
                        &init_ty,
                        init,
                        "incompatible types in variable initializer",
                    );
                }
            }
            if let Some(name) = declarator.child_token(SyntaxKind::Ident) {
                self.declare_local(
                    &name,
                    SymbolKind::LocalVariable,
                    ty,
                    type_range,
                    declarator.range(),
                    modifiers,
                    annotations_from_node(node),
                );
            }
        }
    }

    fn analyze_if(&mut self, node: &SyntaxNode) {
        if let Some(cond) = node.child_node(SyntaxKind::Expr) {
            self.check_condition(&cond);
        }
        for statement in node.children_nodes(SyntaxKind::Statement) {
            self.analyze_statement(&statement);
        }
        if let Some(else_clause) = node.child_node(SyntaxKind::ElseClause) {
            for statement in else_clause.children_nodes(SyntaxKind::Statement) {
                self.analyze_statement(&statement);
            }
        }
    }

    fn analyze_while(&mut self, node: &SyntaxNode) {
        if let Some(cond) = node.child_node(SyntaxKind::Expr) {
            self.check_condition(&cond);
        }
        if let Some(body) = node.child_node(SyntaxKind::Statement) {
            self.analyze_statement(&body);
        }
    }

    fn analyze_do_while(&mut self, node: &SyntaxNode) {
        if let Some(body) = node.child_node(SyntaxKind::Statement) {
            self.analyze_statement(&body);
        }
        if let Some(cond) = node.child_node(SyntaxKind::Expr) {
            self.check_condition(&cond);
        }
    }

    fn analyze_for(&mut self, node: &SyntaxNode) {
        let owner = self.current_owner();
        self.enter_scope(ScopeKind::For, node.range(), owner);
        if let Some(init) = node.child_node(SyntaxKind::ForInit) {
            if let Some(decl) = init.child_node(SyntaxKind::LocalVarDeclNoSemi) {
                self.analyze_local_var_decl(&decl);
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
            self.analyze_statement(&body);
        }
        self.leave_scope();
    }

    fn analyze_enhanced_for(&mut self, node: &SyntaxNode) {
        let owner = self.current_owner();
        self.enter_scope(ScopeKind::For, node.range(), owner);
        let declared = node
            .child_node(SyntaxKind::TypeRef)
            .map_or(Ty::Unknown, |ty| self.resolve_type_ref(&ty));
        let type_range = node.child_node(SyntaxKind::TypeRef).map(|ty| ty.range());
        let iterable_ty = node
            .child_node(SyntaxKind::Expr)
            .map_or(Ty::Unknown, |expr| self.infer_expr(&expr));
        let element_ty = match iterable_ty {
            Ty::Array(element) => *element,
            _ => declared,
        };
        if let Some(name) = node.child_token(SyntaxKind::Ident) {
            let modifiers = modifiers_from_node(node);
            self.declare_local(
                &name,
                SymbolKind::LocalVariable,
                element_ty,
                type_range,
                node.range(),
                modifiers,
                annotations_from_node(node),
            );
        }
        if let Some(body) = node.child_node(SyntaxKind::Statement) {
            self.analyze_statement(&body);
        }
        self.leave_scope();
    }

    fn analyze_return(&mut self, node: &SyntaxNode) {
        let Some(expected) = self.current_return.clone() else {
            if let Some(value) = node.child_node(SyntaxKind::Expr) {
                self.infer_expr(&value);
            }
            return;
        };
        if expected == Ty::Void {
            if let Some(value) = node.child_node(SyntaxKind::Expr) {
                self.infer_expr(&value);
                self.emit_diagnostic(
                    "E0002",
                    "incompatible types: unexpected return value".to_string(),
                    node.range(),
                );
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
                self.emit_diagnostic(
                    "E0003",
                    format!("missing return value: expected {}", expected.display_name()),
                    node.range(),
                );
            }
        }
    }

    fn analyze_try(&mut self, node: &SyntaxNode) {
        let owner = self.current_owner();
        self.enter_scope(ScopeKind::Block, node.range(), owner);
        if let Some(resources) = node.child_node(SyntaxKind::ResourceList) {
            for resource in resources.children_nodes(SyntaxKind::Resource) {
                if let Some(inner) = resource.first_child_node() {
                    if inner.kind() == SyntaxKind::LocalVarDeclNoSemi {
                        self.analyze_local_var_decl(inner);
                    } else if inner.kind() == SyntaxKind::Expr {
                        self.infer_expr(inner);
                    }
                }
            }
        }
        if let Some(body) = node.child_node(SyntaxKind::Block) {
            self.analyze_block_contents(&body);
        }
        self.leave_scope();
        for catch in node.children_nodes(SyntaxKind::CatchClause) {
            self.enter_scope(ScopeKind::Catch, catch.range(), owner);
            let mut catch_ty = Ty::Unknown;
            let mut catch_type_range = None;
            if let Some(types) = catch.child_node(SyntaxKind::TypeList) {
                for (index, type_ref) in
                    types.children_nodes(SyntaxKind::TypeRef).iter().enumerate()
                {
                    let ty = self.resolve_type_ref(type_ref);
                    if index == 0 {
                        catch_ty = ty;
                        catch_type_range = Some(type_ref.range());
                    }
                }
            }
            if let Some(name) = catch.child_token(SyntaxKind::Ident) {
                let modifiers = modifiers_from_node(&catch);
                self.declare_local(
                    &name,
                    SymbolKind::LocalVariable,
                    catch_ty,
                    catch_type_range,
                    catch.range(),
                    modifiers,
                    annotations_from_node(&catch),
                );
            }
            if let Some(body) = catch.child_node(SyntaxKind::Block) {
                self.analyze_block_contents(&body);
            }
            self.leave_scope();
        }
        if let Some(finally) = node.child_node(SyntaxKind::FinallyClause) {
            if let Some(body) = finally.child_node(SyntaxKind::Block) {
                self.enter_scope(ScopeKind::Block, body.range(), owner);
                self.analyze_block_contents(&body);
                self.leave_scope();
            }
        }
    }

    fn analyze_switch(&mut self, node: &SyntaxNode) {
        if let Some(selector) = node.child_node(SyntaxKind::Expr) {
            self.infer_expr(&selector);
        }
        let owner = self.current_owner();
        self.enter_scope(ScopeKind::Switch, node.range(), owner);
        for case in node.children_nodes(SyntaxKind::SwitchCase) {
            if let Some(label) = case.child_node(SyntaxKind::SwitchLabel) {
                for list in label.children_nodes(SyntaxKind::ExprList) {
                    for item in list.children_nodes(SyntaxKind::Expr) {
                        self.infer_expr(&item);
                    }
                }
            }
            for statement in case.children_nodes(SyntaxKind::Statement) {
                self.analyze_statement(&statement);
            }
        }
        self.leave_scope();
    }
}

fn candidate_resolution(candidate: &Callable) -> Resolution {
    if let Some(symbol) = candidate.symbol {
        Resolution::Symbol(symbol)
    } else if let Some(name) = &candidate.external_name {
        Resolution::External { name: name.clone() }
    } else {
        Resolution::Unresolved
    }
}

fn callable_arity_ok(candidate: &Callable, arg_count: usize) -> Option<bool> {
    if candidate.is_varargs {
        let minimum = candidate.params.len().saturating_sub(1);
        Some(arg_count >= minimum)
    } else {
        Some(arg_count == candidate.params.len())
    }
}

fn expected_param_type(candidate: &Callable, index: usize, arg_ty: &Ty) -> Option<Ty> {
    if index < candidate.params.len() {
        if candidate.is_varargs && index + 1 >= candidate.params.len() {
            if let Ty::Array(element) = &candidate.params[index] {
                if *arg_ty == **element {
                    return Some((**element).clone());
                }
                if matches!(arg_ty, Ty::Array(_)) {
                    return Some(candidate.params[index].clone());
                }
                return Some((**element).clone());
            }
        }
        return candidate.params.get(index).cloned();
    }
    if candidate.is_varargs {
        return candidate.params.last().map(|param| match param {
            Ty::Array(element) => (**element).clone(),
            other => other.clone(),
        });
    }
    None
}

fn sprocket_semantic_params(params: &str) -> Vec<Ty> {
    crate::model::jtypes_from_descriptor(params)
        .iter()
        .map(Ty::from_jtype)
        .collect()
}

fn ty_for_internal(internal: &str) -> Ty {
    if internal == "java/lang/String" {
        Ty::String
    } else {
        Ty::Class(internal.to_string())
    }
}

fn simple_class_name(name: &str) -> &str {
    name.rsplit(['/', '$']).next().unwrap_or(name)
}

fn class_to_primitive(name: &str) -> Option<&'static str> {
    Some(match simple_class_name(name) {
        "Integer" => "int",
        "Long" => "long",
        "Double" => "double",
        "Float" => "float",
        "Boolean" => "boolean",
        "Character" => "char",
        "Byte" => "byte",
        "Short" => "short",
        _ => return None,
    })
}

fn primitive_of(ty: &Ty) -> Option<&'static str> {
    Some(match ty {
        Ty::Int => "int",
        Ty::Long => "long",
        Ty::Double => "double",
        Ty::Float => "float",
        Ty::Boolean => "boolean",
        Ty::Char => "char",
        Ty::Byte => "byte",
        Ty::Short => "short",
        _ => return None,
    })
}

fn is_reference_or_unknown(ty: &Ty) -> bool {
    matches!(ty, Ty::String | Ty::Class(_) | Ty::Array(_) | Ty::Unknown)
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

fn non_trivia_text(node: &SyntaxNode) -> String {
    let mut text = String::new();
    for token in node.descendant_tokens() {
        if !token.kind().is_trivia() {
            text.push_str(token.text());
        }
    }
    text
}

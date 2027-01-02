use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use sprocket_cst::{SyntaxElement, SyntaxKind, SyntaxNode, TextRange};

use crate::model::{java_lang_class, non_trivia_text};
use crate::source::package_name;
use sprocket_jdk;

use super::{
    Analysis, Diagnostic, ExpressionType, FileId, FileInfo, Modifiers, Occurrence, OccurrenceKind,
    Resolution, Scope, ScopeId, ScopeKind, Symbol, SymbolId, SymbolKind, Ty,
};

pub(super) struct FileInput {
    pub name: String,
    pub text: String,
    pub root: SyntaxNode,
    pub parse_errors: Vec<Diagnostic>,
}

pub(super) fn build(inputs: Vec<FileInput>) -> Analysis {
    let mut builder = Builder::new();
    for (index, input) in inputs.into_iter().enumerate() {
        builder.add_file(FileId(index as u32), input);
    }
    builder.collect_imports();
    for index in 0..builder.types.len() {
        builder.index_type_members(index);
    }
    for index in 0..builder.types.len() {
        builder.analyze_type_body(index);
    }
    builder.finish()
}

pub(super) struct FileData {
    pub(super) name: String,
    pub(super) text: String,
    pub(super) package: String,
    pub(super) scope: ScopeId,
    pub(super) imports: BTreeMap<String, String>,
    pub(super) wildcard_imports: Vec<String>,
    pub(super) static_imports: BTreeMap<String, String>,
    pub(super) static_wildcard_imports: Vec<String>,
}

pub(super) struct TypeDeclData {
    pub file: FileId,
    pub node: SyntaxNode,
    pub body: Option<SyntaxNode>,
    pub symbol: SymbolId,
    pub scope: ScopeId,
    pub internal: String,
    pub kind: SymbolKind,
    pub parent_type: Option<usize>,
    pub superclass: Option<Ty>,
    pub interfaces: Vec<Ty>,
    pub fields: BTreeMap<String, SymbolId>,
    pub methods: BTreeMap<String, Vec<SymbolId>>,
    pub constructors: Vec<SymbolId>,
}

pub(super) struct Builder {
    pub files: Vec<FileData>,
    pub roots: Vec<SyntaxNode>,
    pub symbols: Vec<Symbol>,
    pub scopes: Vec<Scope>,
    pub occurrences: Vec<Occurrence>,
    pub expression_types: Vec<ExpressionType>,
    pub diagnostics: Vec<(FileId, Diagnostic)>,
    pub syntax_diagnostics: Vec<(FileId, Diagnostic)>,
    pub types: Vec<TypeDeclData>,
    pub types_by_internal: BTreeMap<String, usize>,
    pub types_by_symbol: BTreeMap<SymbolId, usize>,
    pub types_by_simple: BTreeMap<String, Vec<usize>>,
    pub decl_symbols: BTreeMap<(FileId, TextRange), SymbolId>,
    pub method_scopes: BTreeMap<SymbolId, ScopeId>,
    pub current_file: FileId,
    pub current_return: Option<Ty>,
    pub scope_stack: Vec<ScopeId>,
    pub type_stack: Vec<usize>,
}

impl Builder {
    fn new() -> Self {
        Self {
            files: Vec::new(),
            roots: Vec::new(),
            symbols: Vec::new(),
            scopes: Vec::new(),
            occurrences: Vec::new(),
            expression_types: Vec::new(),
            diagnostics: Vec::new(),
            syntax_diagnostics: Vec::new(),
            types: Vec::new(),
            types_by_internal: BTreeMap::new(),
            types_by_symbol: BTreeMap::new(),
            types_by_simple: BTreeMap::new(),
            decl_symbols: BTreeMap::new(),
            method_scopes: BTreeMap::new(),
            current_file: FileId(0),
            current_return: None,
            scope_stack: Vec::new(),
            type_stack: Vec::new(),
        }
    }

    fn add_file(&mut self, file_id: FileId, input: FileInput) {
        let package = package_name(&input.root);
        let file_scope = self.add_scope(None, ScopeKind::File, file_id, input.root.range(), None);
        for error in input.parse_errors {
            self.syntax_diagnostics.push((file_id, error));
        }
        self.roots.push(input.root.clone());
        self.files.push(FileData {
            name: input.name,
            text: input.text,
            package: package.clone(),
            scope: file_scope,
            imports: BTreeMap::new(),
            wildcard_imports: Vec::new(),
            static_imports: BTreeMap::new(),
            static_wildcard_imports: Vec::new(),
        });
        self.current_file = file_id;
        self.scope_stack = vec![file_scope];
        let root = input.root;
        for child in root.children() {
            let Some(node) = child.as_node() else {
                continue;
            };
            if node.kind() == SyntaxKind::TypeDecl {
                self.collect_type(file_id, node, None, file_scope);
            }
        }
    }

    fn finish(mut self) -> Analysis {
        let files = self
            .files
            .iter()
            .enumerate()
            .map(|(index, file)| FileInfo {
                id: FileId(index as u32),
                name: file.name.clone(),
                package: file.package.clone(),
                text: file.text.clone(),
            })
            .collect();
        Analysis {
            files,
            roots: core::mem::take(&mut self.roots),
            symbols: core::mem::take(&mut self.symbols),
            scopes: core::mem::take(&mut self.scopes),
            occurrences: core::mem::take(&mut self.occurrences),
            expression_types: core::mem::take(&mut self.expression_types),
            diagnostics: core::mem::take(&mut self.diagnostics),
            syntax_diagnostics: core::mem::take(&mut self.syntax_diagnostics),
        }
    }

    pub(super) fn add_scope(
        &mut self,
        parent: Option<ScopeId>,
        kind: ScopeKind,
        file: FileId,
        range: TextRange,
        owner: Option<SymbolId>,
    ) -> ScopeId {
        let id = ScopeId(self.scopes.len() as u32);
        let depth = parent
            .and_then(|parent| self.scopes.get(parent.index()))
            .map_or(0, |scope| scope.depth + 1);
        self.scopes.push(Scope {
            id,
            parent,
            kind,
            file,
            range,
            owner,
            depth,
            symbols: Vec::new(),
            children: Vec::new(),
        });
        if let Some(parent) = parent
            && let Some(scope) = self.scopes.get_mut(parent.index())
        {
            scope.children.push(id);
        }
        id
    }

    pub(super) fn add_symbol(&mut self, mut symbol: Symbol) -> SymbolId {
        let id = SymbolId(self.symbols.len() as u32);
        symbol.id = id;
        let file = symbol.file;
        let range = symbol.name_range;
        let scope = symbol.scope;
        self.symbols.push(symbol);
        if let Some(scope) = self.scopes.get_mut(scope.index()) {
            scope.symbols.push(id);
        }
        if !range.is_empty() {
            self.decl_symbols.insert((file, range), id);
        }
        id
    }

    pub(super) fn current_scope(&self) -> ScopeId {
        self.scope_stack
            .last()
            .copied()
            .unwrap_or_else(|| self.files[self.current_file.index()].scope)
    }

    pub(super) fn record_occurrence(
        &mut self,
        range: TextRange,
        kind: OccurrenceKind,
        resolution: Resolution,
        ty: Ty,
    ) {
        self.occurrences.push(Occurrence {
            file: self.current_file,
            range,
            kind,
            resolution,
            ty,
            scope: self.current_scope(),
        });
    }

    pub(super) fn record_expression_type(&mut self, range: TextRange, ty: Ty) {
        self.expression_types.push(ExpressionType {
            file: self.current_file,
            range,
            ty,
        });
    }

    pub(super) fn emit_diagnostic(
        &mut self,
        code: &'static str,
        message: String,
        range: TextRange,
    ) {
        self.diagnostics.push((
            self.current_file,
            Diagnostic {
                code,
                message,
                range,
            },
        ));
    }

    pub(super) fn scope_chain(&self, scope: ScopeId) -> Vec<ScopeId> {
        let mut chain = Vec::new();
        let mut current = Some(scope);
        while let Some(id) = current {
            chain.push(id);
            current = self.scopes.get(id.index()).and_then(|scope| scope.parent);
        }
        chain.reverse();
        chain
    }

    pub(super) fn type_chain(&self, index: usize) -> Vec<usize> {
        let mut chain = Vec::new();
        let mut current = Some(index);
        while let Some(id) = current {
            chain.push(id);
            current = self.types.get(id).and_then(|data| data.parent_type);
        }
        chain.reverse();
        chain
    }

    fn collect_type(
        &mut self,
        file: FileId,
        type_decl: &SyntaxNode,
        parent_type: Option<usize>,
        declaring_scope: ScopeId,
    ) {
        let Some(concrete) = type_decl.first_child_node() else {
            return;
        };
        let kind = match concrete.kind() {
            SyntaxKind::ClassDecl => SymbolKind::Class,
            SyntaxKind::InterfaceDecl => SymbolKind::Interface,
            SyntaxKind::EnumDecl => SymbolKind::Enum,
            SyntaxKind::RecordDecl => SymbolKind::Record,
            SyntaxKind::AnnotationTypeDecl => SymbolKind::AnnotationType,
            _ => return,
        };
        let Some(name_token) = concrete.child_token(SyntaxKind::Ident) else {
            return;
        };
        let simple = name_token.text().to_string();
        let package = self.files[file.index()].package.clone();
        let package_path = package.replace('.', "/");
        let internal = if let Some(parent) = parent_type {
            format!("{}${}", self.types[parent].internal, simple)
        } else if package_path.is_empty() {
            simple.clone()
        } else {
            format!("{package_path}/{simple}")
        };
        let parent_symbol = parent_type.map(|parent| self.types[parent].symbol);
        let class_ty = if internal == "java/lang/String" {
            Ty::String
        } else {
            Ty::Class(internal.clone())
        };
        let symbol = self.add_symbol(Symbol {
            id: SymbolId(0),
            name: simple.clone(),
            kind,
            file,
            name_range: name_token.range(),
            declaration_range: concrete.range(),
            scope: declaring_scope,
            owner: parent_symbol,
            ty: class_ty,
            type_range: None,
            parameter_types: Vec::new(),
            is_varargs: false,
            modifiers: modifiers_from_node(concrete),
            annotations: annotations_from_node(concrete),
        });
        let scope = self.add_scope(
            Some(declaring_scope),
            ScopeKind::Type,
            file,
            concrete.range(),
            Some(symbol),
        );
        let body = child_node_ref(concrete, SyntaxKind::ClassBody)
            .or_else(|| child_node_ref(concrete, SyntaxKind::EnumBody))
            .cloned();
        let index = self.types.len();
        self.types.push(TypeDeclData {
            file,
            node: concrete.clone(),
            body: body.clone(),
            symbol,
            scope,
            internal: internal.clone(),
            kind,
            parent_type,
            superclass: None,
            interfaces: Vec::new(),
            fields: BTreeMap::new(),
            methods: BTreeMap::new(),
            constructors: Vec::new(),
        });
        self.types_by_internal.insert(internal, index);
        self.types_by_symbol.insert(symbol, index);
        self.types_by_simple.entry(simple).or_default().push(index);
        if let Some(body) = body {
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
                if member_node.kind() == SyntaxKind::TypeDecl {
                    self.collect_type(file, member_node, Some(index), scope);
                }
            }
        }
    }

    fn collect_imports(&mut self) {
        for file_index in 0..self.files.len() {
            let file_id = FileId(file_index as u32);
            let root = self.roots[file_index].clone();
            let mut imports = BTreeMap::new();
            let mut wildcard_imports = Vec::new();
            let mut static_imports = BTreeMap::new();
            let mut static_wildcard_imports = Vec::new();
            for import in root.children() {
                let Some(import) = import.as_node() else {
                    continue;
                };
                if import.kind() != SyntaxKind::ImportDecl {
                    continue;
                }
                let Some(path_node) = child_node_ref(import, SyntaxKind::ImportPath) else {
                    continue;
                };
                let text = non_trivia_text(path_node);
                let is_static = import.child_token(SyntaxKind::KwStatic).is_some();
                if is_static {
                    if let Some(prefix) = text.strip_suffix(".*") {
                        if let Some(owner) = self.resolve_import_owner(file_id, prefix) {
                            static_wildcard_imports.push(owner);
                        }
                    } else if let Some((owner, member)) = text.rsplit_once('.') {
                        if let Some(owner) = self.resolve_import_owner(file_id, owner) {
                            static_imports.insert(member.to_string(), owner);
                        }
                    }
                    continue;
                }
                if let Some(prefix) = text.strip_suffix(".*") {
                    wildcard_imports.push(prefix.to_string());
                } else if let Some((_, simple)) = text.rsplit_once('.') {
                    if let Some(internal) = self.resolve_qualified_type_path(file_id, &text) {
                        imports.insert(simple.to_string(), internal);
                    }
                } else if !text.is_empty() {
                    if let Some(internal) = self.resolve_qualified_type_path(file_id, &text) {
                        imports.insert(text.clone(), internal);
                    }
                }
            }
            let file = &mut self.files[file_index];
            file.imports = imports;
            file.wildcard_imports = wildcard_imports;
            file.static_imports = static_imports;
            file.static_wildcard_imports = static_wildcard_imports;
        }
    }

    fn resolve_import_owner(&self, file: FileId, text: &str) -> Option<String> {
        self.resolve_qualified_type_path(file, text)
    }

    fn resolve_qualified_type_path(&self, _file: FileId, text: &str) -> Option<String> {
        let candidate = dotted_to_internal(text);
        if self.is_known_type(&candidate) {
            return Some(candidate);
        }
        if text.contains('.') {
            let mut parts = text.split('.');
            if let Some(first) = parts.next() {
                let remainder: Vec<&str> = parts.collect();
                let prefix = dotted_to_internal(first);
                if self.is_known_type(&prefix) {
                    let nested = format!("{prefix}${}", remainder.join("$"));
                    if self.is_known_type(&nested) {
                        return Some(nested);
                    }
                }
            }
        }
        // Explicit imports may refer to external classes that are not in the
        // bundled JDK table. Keep the normalized path as a conservative
        // external name.
        Some(candidate)
    }

    fn is_known_type(&self, internal: &str) -> bool {
        self.types_by_internal.contains_key(internal)
            || sprocket_jdk::class_info(internal).is_some()
    }

    fn index_type_members(&mut self, index: usize) {
        let data = &self.types[index];
        let file = data.file;
        let node = data.node.clone();
        let body = data.body.clone();
        let scope = data.scope;
        let symbol = data.symbol;
        let internal = data.internal.clone();
        let kind = data.kind;
        self.current_file = file;
        self.scope_stack = self.scope_chain(scope);
        self.type_stack = self.type_chain(index);

        // Type parameters are visible in bounds, supertypes, and members.
        if let Some(params) = child_node_ref(&node, SyntaxKind::TypeParamList).cloned() {
            self.declare_type_params(&params, scope, symbol);
        }

        let mut superclass = Some(Ty::Class("java/lang/Object".into()));
        let mut interfaces = Vec::new();
        match kind {
            SymbolKind::Enum => {
                superclass = Some(Ty::Class("java/lang/Enum".into()));
            }
            SymbolKind::Record => {
                superclass = Some(Ty::Class("java/lang/Record".into()));
            }
            SymbolKind::Interface | SymbolKind::AnnotationType => {
                superclass = Some(Ty::Class("java/lang/Object".into()));
            }
            _ => {}
        }
        if let Some(extends) = child_node_ref(&node, SyntaxKind::ExtendsClause) {
            let types = self.resolve_clause_types(extends);
            if kind.is_type() && matches!(kind, SymbolKind::Interface | SymbolKind::AnnotationType)
            {
                interfaces.extend(types);
            } else if let Some(first) = types.into_iter().next() {
                superclass = Some(first);
            }
        }
        if let Some(implements) = child_node_ref(&node, SyntaxKind::ImplementsClause) {
            interfaces.extend(self.resolve_clause_types(implements));
        }
        if let Some(data) = self.types.get_mut(index) {
            data.superclass = superclass;
            data.interfaces = interfaces;
        }

        if kind == SymbolKind::Record {
            if let Some(params) = child_node_ref(&node, SyntaxKind::ParamList).cloned() {
                for param in params.children() {
                    let Some(param) = param.as_node() else {
                        continue;
                    };
                    if param.kind() != SyntaxKind::Param {
                        continue;
                    }
                    let ty = self.resolve_param_type(param);
                    let Some(name_token) = param.child_token(SyntaxKind::Ident) else {
                        continue;
                    };
                    let name = name_token.text().to_string();
                    let type_range =
                        child_node_ref(param, SyntaxKind::TypeRef).map(SyntaxNode::range);
                    let field_symbol = self.add_symbol(Symbol {
                        id: SymbolId(0),
                        name: name.clone(),
                        kind: SymbolKind::Field,
                        file,
                        name_range: name_token.range(),
                        declaration_range: param.range(),
                        scope,
                        owner: Some(symbol),
                        ty,
                        type_range,
                        parameter_types: Vec::new(),
                        is_varargs: false,
                        modifiers: modifiers_from_node(param),
                        annotations: annotations_from_node(param),
                    });
                    if let Some(data) = self.types.get_mut(index) {
                        data.fields.insert(name, field_symbol);
                    }
                }
            }
        }

        if kind == SymbolKind::Enum {
            if let Some(enum_body) = body.as_ref() {
                if let Some(constants) =
                    child_node_ref(enum_body, SyntaxKind::EnumConstantList).cloned()
                {
                    for constant in constants.children() {
                        let Some(constant) = constant.as_node() else {
                            continue;
                        };
                        if constant.kind() != SyntaxKind::EnumConstant {
                            continue;
                        }
                        let Some(name_token) = constant.child_token(SyntaxKind::Ident) else {
                            continue;
                        };
                        let name = name_token.text().to_string();
                        let constant_symbol = self.add_symbol(Symbol {
                            id: SymbolId(0),
                            name: name.clone(),
                            kind: SymbolKind::EnumConstant,
                            file,
                            name_range: name_token.range(),
                            declaration_range: constant.range(),
                            scope,
                            owner: Some(symbol),
                            ty: Ty::Class(internal.clone()),
                            type_range: None,
                            parameter_types: Vec::new(),
                            is_varargs: false,
                            modifiers: modifiers_from_node(constant),
                            annotations: annotations_from_node(constant),
                        });
                        if let Some(data) = self.types.get_mut(index) {
                            data.fields.insert(name, constant_symbol);
                        }
                    }
                }
            }
        }

        let Some(body) = body.as_ref() else {
            return;
        };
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
                    self.index_field_decl(index, file, scope, symbol, member_node);
                }
                SyntaxKind::MethodDecl => {
                    self.index_method_decl(index, file, scope, symbol, member_node, false);
                }
                SyntaxKind::ConstructorDecl => {
                    self.index_method_decl(index, file, scope, symbol, member_node, true);
                }
                // Nested types were collected in the first pass.
                SyntaxKind::TypeDecl | SyntaxKind::InitializerBlock | SyntaxKind::EmptyDecl => {}
                _ => {}
            }
        }
    }

    fn index_field_decl(
        &mut self,
        index: usize,
        file: FileId,
        scope: ScopeId,
        owner: SymbolId,
        member_node: &SyntaxNode,
    ) {
        let type_ref = child_node_ref(member_node, SyntaxKind::TypeRef);
        let type_range = type_ref.map(SyntaxNode::range);
        let ty = type_ref
            .map(|type_ref| self.resolve_type_ref(type_ref))
            .unwrap_or(Ty::Unknown);
        let Some(decls) = child_node_ref(member_node, SyntaxKind::VarDeclList) else {
            return;
        };
        let modifiers = modifiers_from_node(member_node);
        for declarator in decls.children() {
            let Some(declarator) = declarator.as_node() else {
                continue;
            };
            if declarator.kind() != SyntaxKind::VarDeclarator {
                continue;
            }
            let Some(name_token) = declarator.child_token(SyntaxKind::Ident) else {
                continue;
            };
            let name = name_token.text().to_string();
            let field_symbol = self.add_symbol(Symbol {
                id: SymbolId(0),
                name: name.clone(),
                kind: SymbolKind::Field,
                file,
                name_range: name_token.range(),
                declaration_range: declarator.range(),
                scope,
                owner: Some(owner),
                ty: ty.clone(),
                type_range,
                parameter_types: Vec::new(),
                is_varargs: false,
                modifiers,
                annotations: annotations_from_node(member_node),
            });
            if let Some(data) = self.types.get_mut(index) {
                data.fields.insert(name, field_symbol);
            }
        }
    }

    fn index_method_decl(
        &mut self,
        index: usize,
        file: FileId,
        type_scope: ScopeId,
        type_symbol: SymbolId,
        node: &SyntaxNode,
        is_constructor: bool,
    ) {
        let Some(name_token) = node.child_token(SyntaxKind::Ident) else {
            return;
        };
        let name = name_token.text().to_string();
        let kind = if is_constructor {
            SymbolKind::Constructor
        } else {
            SymbolKind::Method
        };
        let method_symbol = self.add_symbol(Symbol {
            id: SymbolId(0),
            name: name.clone(),
            kind,
            file,
            name_range: name_token.range(),
            declaration_range: node.range(),
            scope: type_scope,
            owner: Some(type_symbol),
            ty: if is_constructor {
                Ty::Void
            } else {
                Ty::Unknown
            },
            type_range: None,
            parameter_types: Vec::new(),
            is_varargs: false,
            modifiers: modifiers_from_node(node),
            annotations: annotations_from_node(node),
        });
        if let Some(data) = self.types.get_mut(index) {
            if is_constructor {
                data.constructors.push(method_symbol);
            } else {
                data.methods.entry(name).or_default().push(method_symbol);
            }
        }
        let method_scope = self.add_scope(
            Some(type_scope),
            ScopeKind::Method,
            file,
            node.range(),
            Some(method_symbol),
        );
        self.method_scopes.insert(method_symbol, method_scope);
        self.scope_stack.push(method_scope);
        if let Some(params) = child_node_ref(node, SyntaxKind::TypeParamList).cloned() {
            self.declare_type_params(&params, method_scope, method_symbol);
        }
        let type_range = if is_constructor {
            None
        } else {
            child_node_ref(node, SyntaxKind::TypeRef).map(SyntaxNode::range)
        };
        let return_ty = if is_constructor {
            Ty::Void
        } else {
            child_node_ref(node, SyntaxKind::TypeRef)
                .map(|type_ref| self.resolve_type_ref(type_ref))
                .unwrap_or(Ty::Unknown)
        };
        let (parameter_types, is_varargs) =
            self.index_params(node, method_scope, method_symbol, file);
        if let Some(symbol) = self.symbols.get_mut(method_symbol.index()) {
            symbol.ty = return_ty;
            symbol.type_range = type_range;
            symbol.parameter_types = parameter_types;
            symbol.is_varargs = is_varargs;
        }
        self.scope_stack.pop();
    }

    fn index_params(
        &mut self,
        node: &SyntaxNode,
        method_scope: ScopeId,
        method_symbol: SymbolId,
        file: FileId,
    ) -> (Vec<Ty>, bool) {
        let mut parameter_types = Vec::new();
        let mut is_varargs = false;
        let Some(params) = child_node_ref(node, SyntaxKind::ParamList).cloned() else {
            return (parameter_types, is_varargs);
        };
        let params: Vec<SyntaxNode> = params
            .children()
            .iter()
            .filter_map(SyntaxElement::as_node)
            .filter(|param| param.kind() == SyntaxKind::Param)
            .cloned()
            .collect();
        let param_count = params.len();
        for (index, param) in params.iter().enumerate() {
            let ty = self.resolve_param_type(param);
            let varargs_here = param.child_token(SyntaxKind::Ellipsis).is_some();
            if varargs_here && index + 1 == param_count {
                is_varargs = true;
            }
            let Some(name_token) = param.child_token(SyntaxKind::Ident) else {
                parameter_types.push(ty);
                continue;
            };
            self.add_symbol(Symbol {
                id: SymbolId(0),
                name: name_token.text().to_string(),
                kind: SymbolKind::Parameter,
                file,
                name_range: name_token.range(),
                declaration_range: param.range(),
                scope: method_scope,
                owner: Some(method_symbol),
                ty: ty.clone(),
                type_range: child_node_ref(param, SyntaxKind::TypeRef).map(SyntaxNode::range),
                parameter_types: Vec::new(),
                is_varargs: false,
                modifiers: modifiers_from_node(param),
                annotations: annotations_from_node(param),
            });
            parameter_types.push(ty);
        }
        (parameter_types, is_varargs)
    }

    pub(super) fn resolve_param_type(&mut self, param: &SyntaxNode) -> Ty {
        let mut ty = child_node_ref(param, SyntaxKind::TypeRef)
            .map(|type_ref| self.resolve_type_ref(type_ref))
            .unwrap_or(Ty::Unknown);
        let trailing_dims = param
            .children()
            .iter()
            .filter_map(SyntaxElement::as_token)
            .filter(|token| token.kind() == SyntaxKind::LBracket)
            .count();
        for _ in 0..trailing_dims {
            ty = Ty::Array(Box::new(ty));
        }
        if param.child_token(SyntaxKind::Ellipsis).is_some() {
            ty = Ty::Array(Box::new(ty));
        }
        ty
    }

    fn declare_type_params(&mut self, list: &SyntaxNode, scope: ScopeId, owner: SymbolId) {
        let params: Vec<SyntaxNode> = list
            .children()
            .iter()
            .filter_map(SyntaxElement::as_node)
            .filter(|node| node.kind() == SyntaxKind::TypeParam)
            .cloned()
            .collect();
        for param in params {
            let Some(name_token) = param.child_token(SyntaxKind::Ident) else {
                continue;
            };
            self.add_symbol(Symbol {
                id: SymbolId(0),
                name: name_token.text().to_string(),
                kind: SymbolKind::TypeParameter,
                file: self.current_file,
                name_range: name_token.range(),
                declaration_range: param.range(),
                scope,
                owner: Some(owner),
                ty: Ty::Unknown,
                type_range: None,
                parameter_types: Vec::new(),
                is_varargs: false,
                modifiers: modifiers_from_node(&param),
                annotations: annotations_from_node(&param),
            });
            let bounds: Vec<SyntaxNode> = param
                .children()
                .iter()
                .filter_map(SyntaxElement::as_node)
                .filter(|node| node.kind() == SyntaxKind::TypeRef)
                .cloned()
                .collect();
            for bound in bounds {
                self.resolve_type_ref(&bound);
            }
        }
    }

    fn resolve_clause_types(&mut self, clause: &SyntaxNode) -> Vec<Ty> {
        let mut type_refs = Vec::new();
        if let Some(list) = child_node_ref(clause, SyntaxKind::TypeList).cloned() {
            type_refs.extend(
                list.children()
                    .iter()
                    .filter_map(SyntaxElement::as_node)
                    .filter(|node| node.kind() == SyntaxKind::TypeRef)
                    .cloned(),
            );
        } else {
            type_refs.extend(
                clause
                    .children()
                    .iter()
                    .filter_map(SyntaxElement::as_node)
                    .filter(|node| node.kind() == SyntaxKind::TypeRef)
                    .cloned(),
            );
        }
        type_refs
            .iter()
            .map(|type_ref| self.resolve_type_ref(type_ref))
            .collect()
    }

    pub(super) fn resolve_type_ref(&mut self, type_ref: &SyntaxNode) -> Ty {
        let concrete = type_ref_concrete(type_ref);
        match concrete.kind() {
            SyntaxKind::PrimitiveType => match concrete
                .first_token()
                .map(|token| token.text().to_string())
                .as_deref()
            {
                Some("byte") => Ty::Byte,
                Some("short") => Ty::Short,
                Some("char") => Ty::Char,
                Some("int") => Ty::Int,
                Some("long") => Ty::Long,
                Some("float") => Ty::Float,
                Some("double") => Ty::Double,
                Some("boolean") => Ty::Boolean,
                _ => Ty::Unknown,
            },
            SyntaxKind::VoidType => Ty::Void,
            SyntaxKind::ArrayType => {
                let element = child_node_ref(concrete, SyntaxKind::TypeRef)
                    .map(|element| self.resolve_type_ref(element))
                    .unwrap_or(Ty::Unknown);
                Ty::Array(Box::new(element))
            }
            SyntaxKind::NamedType => {
                if let Some(type_args) = child_node_ref(concrete, SyntaxKind::TypeArgs).cloned() {
                    self.resolve_type_arg_children(&type_args);
                }
                let Some(name_node) = child_node_ref(concrete, SyntaxKind::QualifiedName) else {
                    return Ty::Unknown;
                };
                let name = non_trivia_text(name_node);
                if name == "var" {
                    return Ty::Unknown;
                }
                let range = name_node.range();
                let (ty, resolution) = self.resolve_named_type(&name);
                self.record_occurrence(range, OccurrenceKind::Type, resolution, ty.clone());
                ty
            }
            _ => Ty::Unknown,
        }
    }

    fn resolve_type_arg_children(&mut self, node: &SyntaxNode) {
        let children: Vec<SyntaxNode> = node
            .children()
            .iter()
            .filter_map(SyntaxElement::as_node)
            .cloned()
            .collect();
        for child in children {
            if child.kind() == SyntaxKind::TypeRef {
                self.resolve_type_ref(&child);
            } else {
                self.resolve_type_arg_children(&child);
            }
        }
    }

    fn lookup_scope_type_symbol(&self, name: &str) -> Option<SymbolId> {
        for scope_id in self.scope_stack.iter().rev() {
            let scope = self.scopes.get(scope_id.index())?;
            for symbol_id in scope.symbols.iter().rev() {
                let symbol = self.symbols.get(symbol_id.index())?;
                if symbol.name == name
                    && (symbol.kind == SymbolKind::TypeParameter || symbol.kind.is_type())
                {
                    return Some(*symbol_id);
                }
            }
        }
        None
    }

    fn internal_of_type_symbol(&self, symbol: SymbolId) -> Option<String> {
        let index = self.types_by_symbol.get(&symbol)?;
        Some(self.types[*index].internal.clone())
    }

    fn classify_internal(&self, internal: &str) -> Option<(Ty, Resolution)> {
        if let Some(index) = self.types_by_internal.get(internal) {
            let symbol = self.types[*index].symbol;
            let ty = self.symbols[symbol.index()].ty.clone();
            return Some((ty, Resolution::Symbol(symbol)));
        }
        if sprocket_jdk::class_info(internal).is_some() || sprocket_jdk::class_exists(internal) {
            let ty = if internal == "java/lang/String" {
                Ty::String
            } else {
                Ty::Class(internal.to_string())
            };
            return Some((
                ty,
                Resolution::External {
                    name: internal.to_string(),
                },
            ));
        }
        None
    }

    fn known_type_internal(&self, internal: &str) -> bool {
        self.types_by_internal.contains_key(internal)
            || sprocket_jdk::class_info(internal).is_some()
    }

    fn lookup_simple_internal(&self, name: &str) -> Option<String> {
        if let Some(symbol) = self.lookup_scope_type_symbol(name) {
            if let Some(internal) = self.internal_of_type_symbol(symbol) {
                return Some(internal);
            }
        }
        let file = &self.files[self.current_file.index()];
        if let Some(internal) = file.imports.get(name) {
            return Some(internal.clone());
        }
        if let Some(owner) = file.static_imports.get(name) {
            let nested = format!("{owner}${name}");
            if self.known_type_internal(&nested) {
                return Some(nested);
            }
        }
        for owner in &file.static_wildcard_imports {
            let nested = format!("{owner}${name}");
            if self.known_type_internal(&nested) {
                return Some(nested);
            }
        }
        let package_path = file.package.replace('.', "/");
        let same_package = if package_path.is_empty() {
            name.to_string()
        } else {
            format!("{package_path}/{name}")
        };
        if self.known_type_internal(&same_package) {
            return Some(same_package);
        }
        if let Some(internal) = java_lang_class(name) {
            return Some(internal);
        }
        for prefix in &file.wildcard_imports {
            let prefix_path = prefix.replace('.', "/");
            let candidate = if prefix_path.is_empty() {
                name.to_string()
            } else {
                format!("{prefix_path}/{name}")
            };
            if self.known_type_internal(&candidate) {
                return Some(candidate);
            }
            // `import Outer.*;` where `Outer` is a type and `name` is nested.
            if let Some(prefix_internal) = self.nested_prefix_internal(prefix) {
                let nested = format!("{prefix_internal}${name}");
                if self.known_type_internal(&nested) {
                    return Some(nested);
                }
            }
        }
        if let Some(resolved) = sprocket_jdk::resolve_simple_class(name, &file.wildcard_imports) {
            return Some(resolved);
        }
        if let Some(internal) = sprocket_jdk::resolve_simple_class(name, &[]) {
            return Some(internal);
        }
        if !file.wildcard_imports.is_empty() {
            let prefix_path = file.wildcard_imports[0].replace('.', "/");
            if prefix_path.is_empty() {
                return Some(name.to_string());
            }
            return Some(format!("{prefix_path}/{name}"));
        }
        None
    }

    fn nested_prefix_internal(&self, prefix: &str) -> Option<String> {
        let candidate = dotted_to_internal(prefix);
        self.known_type_internal(&candidate).then_some(candidate)
    }

    pub(super) fn resolve_named_type(&self, name: &str) -> (Ty, Resolution) {
        if name == "var" {
            return (Ty::Unknown, Resolution::Builtin);
        }
        if !name.contains('.')
            && let Some(symbol) = self.lookup_scope_type_symbol(name)
        {
            let symbol_data = &self.symbols[symbol.index()];
            if symbol_data.kind == SymbolKind::TypeParameter {
                return (Ty::Unknown, Resolution::Symbol(symbol));
            }
            return (symbol_data.ty.clone(), Resolution::Symbol(symbol));
        }
        if !name.contains('.') {
            if let Some(internal) = self.lookup_simple_internal(name) {
                if let Some((ty, resolution)) = self.classify_internal(&internal) {
                    return (ty, resolution);
                }
                return (
                    Ty::Class(internal.clone()),
                    Resolution::External { name: internal },
                );
            }
            return (Ty::Class(name.to_string()), Resolution::Unresolved);
        }
        if let Some(internal) = self.resolve_dotted_internal(name) {
            if let Some((ty, resolution)) = self.classify_internal(&internal) {
                return (ty, resolution);
            }
            return (
                Ty::Class(internal.clone()),
                Resolution::External { name: internal },
            );
        }
        (Ty::Class(name.replace('.', "/")), Resolution::Unresolved)
    }

    fn resolve_dotted_internal(&self, name: &str) -> Option<String> {
        let direct = dotted_to_internal(name);
        if self.known_type_internal(&direct) {
            return Some(direct);
        }
        if let Some((first, rest)) = name.split_once('.') {
            if let Some(base) = self.lookup_simple_internal(first) {
                let candidate = format!("{base}${}", rest.replace('.', "$"));
                if self.known_type_internal(&candidate) {
                    return Some(candidate);
                }
            }
        }
        None
    }
}

pub(super) fn child_node_ref(node: &SyntaxNode, kind: SyntaxKind) -> Option<&SyntaxNode> {
    node.children().iter().find_map(|child| match child {
        SyntaxElement::Node(child) if child.kind() == kind => Some(child),
        _ => None,
    })
}

pub(super) fn type_ref_concrete(node: &SyntaxNode) -> &SyntaxNode {
    if node.kind() == SyntaxKind::TypeRef {
        node.children()
            .iter()
            .find_map(|child| match child {
                SyntaxElement::Node(child)
                    if child.kind() != SyntaxKind::Annotation
                        && child.kind() != SyntaxKind::Error =>
                {
                    Some(child)
                }
                _ => None,
            })
            .unwrap_or(node)
    } else {
        node
    }
}

pub(super) fn annotations_from_node(node: &SyntaxNode) -> Vec<String> {
    let mut annotations = Vec::new();
    for child in node.children() {
        let Some(child) = child.as_node() else {
            continue;
        };
        match child.kind() {
            SyntaxKind::Modifier => {
                if let Some(annotation) = child.child_node(SyntaxKind::Annotation) {
                    push_annotation_name(&annotation, &mut annotations);
                }
            }
            SyntaxKind::Annotation => push_annotation_name(child, &mut annotations),
            SyntaxKind::TypeRef => {
                for nested in child.children() {
                    let Some(nested) = nested.as_node() else {
                        continue;
                    };
                    if nested.kind() == SyntaxKind::Annotation {
                        push_annotation_name(nested, &mut annotations);
                    }
                }
            }
            _ => {}
        }
    }
    annotations
}

fn push_annotation_name(annotation: &SyntaxNode, annotations: &mut Vec<String>) {
    let Some(name) = annotation.child_node(SyntaxKind::QualifiedName) else {
        return;
    };
    let text = non_trivia_text(&name);
    if text.is_empty() {
        return;
    }
    let simple = text.rsplit('.').next().unwrap_or(&text);
    annotations.push(simple.to_string());
}

pub(super) fn modifiers_from_node(node: &SyntaxNode) -> Modifiers {
    let mut modifiers = Modifiers::default();
    for modifier in node.children() {
        let Some(modifier) = modifier.as_node() else {
            continue;
        };
        if modifier.kind() != SyntaxKind::Modifier {
            continue;
        }
        let Some(token) = modifier.first_token() else {
            continue;
        };
        match token.kind() {
            SyntaxKind::KwPublic => modifiers.is_public = true,
            SyntaxKind::KwProtected => modifiers.is_protected = true,
            SyntaxKind::KwPrivate => modifiers.is_private = true,
            SyntaxKind::KwStatic => modifiers.is_static = true,
            SyntaxKind::KwFinal => modifiers.is_final = true,
            SyntaxKind::KwAbstract => modifiers.is_abstract = true,
            SyntaxKind::KwDefault => modifiers.is_default = true,
            SyntaxKind::KwNative => modifiers.is_native = true,
            SyntaxKind::KwSynchronized => modifiers.is_synchronized = true,
            SyntaxKind::KwVolatile => modifiers.is_volatile = true,
            SyntaxKind::KwTransient => modifiers.is_transient = true,
            _ => {}
        }
    }
    modifiers
}

fn dotted_to_internal(name: &str) -> String {
    let parts: Vec<&str> = name.split('.').collect();
    if let Some(position) = parts
        .iter()
        .position(|part| part.chars().next().is_some_and(char::is_uppercase))
    {
        let package_part = parts[..position].join("/");
        let type_part = parts[position..].join("$");
        if package_part.is_empty() {
            type_part
        } else {
            format!("{package_part}/{type_part}")
        }
    } else {
        name.replace('.', "/")
    }
}

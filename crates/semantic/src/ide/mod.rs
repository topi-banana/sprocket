//! Tolerant, position-preserving semantic index for IDE, linter, and CLI use.
//!
//! This module shares the JDK metadata of [`sprocket_jdk`] and the source
//! model of [`crate::model`] while operating directly on the lossless CST. It
//! never bails out on incomplete input: missing names, types, and bodies are
//! represented as unknown facts and resolution simply records `Unresolved`.
//!
//! # Structure
//!
//! * [`Analysis`] owns the workspace facts (files, symbols, scopes,
//!   occurrences, expression types, and diagnostics).
//! * [`Symbol`] and [`Scope`] describe declarations and lexical structure.
//! * [`Occurrence`] records a reference site and its [`Resolution`].
//! * [`Diagnostic`] is separate from resolution facts.
//! * [`SourceFile`] and [`Workspace`] support multi-file analysis.

mod builder;
mod diagnostic;
mod infer;
mod ty;
mod workspace;

pub use diagnostic::Diagnostic;
pub use ty::Ty;
pub use workspace::{SourceFile, Workspace};

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use sprocket_cst::{SyntaxNode, TextRange};

/// Identifier of a file inside an [`Analysis`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FileId(pub u32);

impl FileId {
    #[must_use]
    pub const fn new(raw: u32) -> Self {
        Self(raw)
    }

    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// Identifier of a [`Symbol`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SymbolId(pub u32);

impl SymbolId {
    #[must_use]
    pub const fn new(raw: u32) -> Self {
        Self(raw)
    }

    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// Identifier of a [`Scope`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ScopeId(pub u32);

impl ScopeId {
    #[must_use]
    pub const fn new(raw: u32) -> Self {
        Self(raw)
    }

    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// Kind of a declared Java symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SymbolKind {
    Class,
    Interface,
    Enum,
    Record,
    AnnotationType,
    Field,
    EnumConstant,
    Method,
    Constructor,
    Parameter,
    LocalVariable,
    TypeParameter,
}

impl SymbolKind {
    #[must_use]
    pub const fn is_type(self) -> bool {
        matches!(
            self,
            Self::Class | Self::Interface | Self::Enum | Self::Record | Self::AnnotationType
        )
    }

    #[must_use]
    pub const fn is_member(self) -> bool {
        matches!(
            self,
            Self::Field | Self::EnumConstant | Self::Method | Self::Constructor
        )
    }

    #[must_use]
    pub const fn is_callable(self) -> bool {
        matches!(self, Self::Method | Self::Constructor)
    }
}

/// Source modifiers attached to a symbol.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub is_public: bool,
    pub is_protected: bool,
    pub is_private: bool,
    pub is_static: bool,
    pub is_final: bool,
    pub is_abstract: bool,
    pub is_default: bool,
    pub is_native: bool,
    pub is_synchronized: bool,
    pub is_volatile: bool,
    pub is_transient: bool,
}

/// A declared symbol in the workspace.
#[derive(Debug, Clone)]
pub struct Symbol {
    pub id: SymbolId,
    pub name: String,
    pub kind: SymbolKind,
    pub file: FileId,
    /// Range of the declaring identifier token.
    pub name_range: TextRange,
    /// Range of the whole declaration node.
    pub declaration_range: TextRange,
    /// Lexical scope in which the symbol is declared.
    pub scope: ScopeId,
    /// Containing type or callable symbol, when applicable.
    pub owner: Option<SymbolId>,
    /// Inferred type of the symbol. Methods store their return type.
    pub ty: Ty,
    /// Range of the declared type reference, when present.
    pub type_range: Option<TextRange>,
    /// Parameter types for methods and constructors.
    pub parameter_types: Vec<Ty>,
    /// Whether the final parameter is varargs.
    pub is_varargs: bool,
    pub modifiers: Modifiers,
    /// Simple names of annotations attached to this declaration, such as
    /// `Nullable` or `NonNull`.
    pub annotations: Vec<String>,
}

impl Symbol {
    /// Whether this declaration carries an annotation with `simple_name`.
    ///
    /// Qualified annotations are stored by their simple name, but this helper
    /// also tolerates fully qualified spellings for defensive matching.
    #[must_use]
    pub fn has_annotation(&self, simple_name: &str) -> bool {
        self.annotations.iter().any(|annotation| {
            annotation == simple_name || annotation.rsplit('.').next() == Some(simple_name)
        })
    }

    /// Format a compact, human-readable signature for hover/completion.
    #[must_use]
    pub fn signature(&self) -> String {
        let mut out = String::new();
        match self.kind {
            SymbolKind::Class => {
                out.push_str("class ");
                out.push_str(&self.name);
            }
            SymbolKind::Interface => {
                out.push_str("interface ");
                out.push_str(&self.name);
            }
            SymbolKind::Enum => {
                out.push_str("enum ");
                out.push_str(&self.name);
            }
            SymbolKind::Record => {
                out.push_str("record ");
                out.push_str(&self.name);
            }
            SymbolKind::AnnotationType => {
                out.push_str("@interface ");
                out.push_str(&self.name);
            }
            SymbolKind::TypeParameter => {
                out.push_str(&self.name);
            }
            SymbolKind::Method | SymbolKind::Constructor => {
                if self.kind == SymbolKind::Method {
                    out.push_str(&self.ty.display_name());
                    out.push(' ');
                }
                out.push_str(&self.name);
                out.push('(');
                for (index, param) in self.parameter_types.iter().enumerate() {
                    if index > 0 {
                        out.push_str(", ");
                    }
                    if self.is_varargs && index + 1 == self.parameter_types.len() {
                        if let Ty::Array(element) = param {
                            out.push_str(&element.display_name());
                            out.push_str("...");
                        } else {
                            out.push_str(&param.display_name());
                        }
                    } else {
                        out.push_str(&param.display_name());
                    }
                }
                out.push(')');
            }
            _ => {
                out.push_str(&self.ty.display_name());
                out.push(' ');
                out.push_str(&self.name);
            }
        }
        out
    }
}

/// Kind of lexical scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScopeKind {
    File,
    Type,
    Method,
    Block,
    For,
    Catch,
    Lambda,
    Switch,
}

/// A lexical scope.
#[derive(Debug, Clone)]
pub struct Scope {
    pub id: ScopeId,
    pub parent: Option<ScopeId>,
    pub kind: ScopeKind,
    pub file: FileId,
    pub range: TextRange,
    pub owner: Option<SymbolId>,
    pub depth: u32,
    /// Symbols declared directly in this scope.
    pub symbols: Vec<SymbolId>,
    pub children: Vec<ScopeId>,
}

/// Kind of a reference occurrence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OccurrenceKind {
    /// A value or type name used as an expression qualifier.
    Reference,
    /// A type name in a type position.
    Type,
    /// A method or constructor call name.
    Call,
    /// A field or enum constant access.
    FieldAccess,
}

/// Result of resolving an [`Occurrence`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    Symbol(SymbolId),
    External { name: String },
    Builtin,
    Unresolved,
}

/// A resolved (or unresolved) reference site.
#[derive(Debug, Clone)]
pub struct Occurrence {
    pub file: FileId,
    pub range: TextRange,
    pub kind: OccurrenceKind,
    pub resolution: Resolution,
    pub ty: Ty,
    pub scope: ScopeId,
}

/// Type inferred for an expression range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpressionType {
    pub file: FileId,
    pub range: TextRange,
    pub ty: Ty,
}

/// Metadata for one analyzed source file.
#[derive(Debug, Clone)]
pub struct FileInfo {
    pub id: FileId,
    pub name: String,
    pub package: String,
    pub text: String,
}

/// Result of analyzing one or more Java source files.
#[derive(Debug, Clone, Default)]
pub struct Analysis {
    pub(crate) files: Vec<FileInfo>,
    pub(crate) roots: Vec<SyntaxNode>,
    pub(crate) symbols: Vec<Symbol>,
    pub(crate) scopes: Vec<Scope>,
    pub(crate) occurrences: Vec<Occurrence>,
    pub(crate) expression_types: Vec<ExpressionType>,
    pub(crate) diagnostics: Vec<(FileId, Diagnostic)>,
    pub(crate) syntax_diagnostics: Vec<(FileId, Diagnostic)>,
}

impl Analysis {
    /// Analyze a single source text.
    #[must_use]
    pub fn from_source(source: &str) -> Self {
        Self::from_sources(&[SourceFile::new("<memory>", source)])
    }

    /// Analyze a slice of source files together.
    #[must_use]
    pub fn from_sources(sources: &[SourceFile]) -> Self {
        let inputs = sources
            .iter()
            .map(|source| {
                let parsed = sprocket_cst::parse(&source.text);
                builder::FileInput {
                    name: source.name.clone(),
                    text: source.text.clone(),
                    root: parsed.root().clone(),
                    parse_errors: parsed
                        .errors()
                        .iter()
                        .map(|error| Diagnostic {
                            code: "syntax",
                            message: error.message.clone(),
                            range: error.range,
                        })
                        .collect(),
                }
            })
            .collect();
        builder::build(inputs)
    }

    /// Analyze an already parsed syntax tree as a single unnamed file.
    #[must_use]
    pub fn from_syntax(root: &SyntaxNode) -> Self {
        builder::build(alloc::vec![builder::FileInput {
            name: "<syntax>".into(),
            text: root.text(),
            root: root.clone(),
            parse_errors: Vec::new(),
        }])
    }

    /// Analyze an already parsed syntax tree with a file name.
    #[must_use]
    pub fn from_syntax_named(name: &str, root: &SyntaxNode) -> Self {
        builder::build(alloc::vec![builder::FileInput {
            name: name.into(),
            text: root.text(),
            root: root.clone(),
            parse_errors: Vec::new(),
        }])
    }

    /// Analyze a workspace.
    #[must_use]
    pub fn from_workspace(workspace: &Workspace) -> Self {
        Self::from_sources(workspace.files())
    }

    #[must_use]
    pub fn files(&self) -> &[FileInfo] {
        &self.files
    }

    #[must_use]
    pub fn file(&self, id: FileId) -> Option<&FileInfo> {
        self.files.get(id.index())
    }

    #[must_use]
    pub fn file_by_name(&self, name: &str) -> Option<FileId> {
        self.files
            .iter()
            .find(|file| file.name == name)
            .map(|file| file.id)
    }

    #[must_use]
    pub fn root(&self, id: FileId) -> Option<&SyntaxNode> {
        self.roots.get(id.index())
    }

    #[must_use]
    pub fn symbols(&self) -> &[Symbol] {
        &self.symbols
    }

    #[must_use]
    pub fn symbol(&self, id: SymbolId) -> Option<&Symbol> {
        self.symbols.get(id.index())
    }

    #[must_use]
    pub fn scopes(&self) -> &[Scope] {
        &self.scopes
    }

    #[must_use]
    pub fn scope(&self, id: ScopeId) -> Option<&Scope> {
        self.scopes.get(id.index())
    }

    #[must_use]
    pub fn occurrences(&self) -> &[Occurrence] {
        &self.occurrences
    }

    #[must_use]
    pub fn expression_types(&self) -> &[ExpressionType] {
        &self.expression_types
    }

    pub fn symbols_in_file(&self, file: FileId) -> impl Iterator<Item = &Symbol> {
        self.symbols
            .iter()
            .filter(move |symbol| symbol.file == file)
    }

    pub fn scopes_in_file(&self, file: FileId) -> impl Iterator<Item = &Scope> {
        self.scopes.iter().filter(move |scope| scope.file == file)
    }

    pub fn occurrences_in_file(&self, file: FileId) -> impl Iterator<Item = &Occurrence> {
        self.occurrences
            .iter()
            .filter(move |occurrence| occurrence.file == file)
    }

    pub fn expression_types_in_file(&self, file: FileId) -> impl Iterator<Item = &ExpressionType> {
        self.expression_types
            .iter()
            .filter(move |entry| entry.file == file)
    }

    /// Semantic diagnostics for all files.
    pub fn diagnostics(&self) -> impl Iterator<Item = (FileId, &Diagnostic)> {
        self.diagnostics
            .iter()
            .map(|(file, diagnostic)| (*file, diagnostic))
    }

    pub fn diagnostics_in_file(&self, file: FileId) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics
            .iter()
            .filter(move |(entry_file, _)| *entry_file == file)
            .map(|(_, diagnostic)| diagnostic)
    }

    /// Syntax diagnostics collected while parsing source files.
    pub fn syntax_diagnostics_in_file(&self, file: FileId) -> impl Iterator<Item = &Diagnostic> {
        self.syntax_diagnostics
            .iter()
            .filter(move |(entry_file, _)| *entry_file == file)
            .map(|(_, diagnostic)| diagnostic)
    }

    /// References (non-declaration occurrences) targeting `symbol`.
    pub fn references(&self, symbol: SymbolId) -> impl Iterator<Item = &Occurrence> {
        self.occurrences
            .iter()
            .filter(move |occurrence| occurrence.resolution == Resolution::Symbol(symbol))
    }

    /// Number of reference occurrences targeting `symbol`.
    #[must_use]
    pub fn reference_count(&self, symbol: SymbolId) -> usize {
        self.references(symbol).count()
    }

    /// Innermost scope containing `offset`.
    #[must_use]
    pub fn scope_at(&self, file: FileId, offset: usize) -> Option<&Scope> {
        self.scopes
            .iter()
            .filter(|scope| scope.file == file && scope.range.contains(offset))
            .min_by_key(|scope| (scope.range.len(), core::cmp::Reverse(scope.depth)))
    }

    /// Occurrence whose range contains `offset`.
    #[must_use]
    pub fn occurrence_at(&self, file: FileId, offset: usize) -> Option<&Occurrence> {
        self.occurrences
            .iter()
            .filter(|occurrence| occurrence.file == file && occurrence.range.contains(offset))
            .min_by_key(|occurrence| occurrence.range.len())
    }

    /// Symbol declared at `offset` or targeted by the occurrence at `offset`.
    #[must_use]
    pub fn symbol_at(&self, file: FileId, offset: usize) -> Option<&Symbol> {
        if let Some(symbol) = self
            .symbols
            .iter()
            .find(|symbol| symbol.file == file && symbol.name_range.contains(offset))
        {
            return Some(symbol);
        }
        let occurrence = self.occurrence_at(file, offset)?;
        match occurrence.resolution {
            Resolution::Symbol(id) => self.symbol(id),
            _ => None,
        }
    }

    /// Type of the most specific expression containing `offset`.
    #[must_use]
    pub fn type_at(&self, file: FileId, offset: usize) -> Option<&Ty> {
        self.expression_types
            .iter()
            .filter(|entry| entry.file == file && entry.range.contains(offset))
            .min_by_key(|entry| entry.range.len())
            .map(|entry| &entry.ty)
    }

    /// Type of the symbol or occurrence at `offset`, falling back to expression
    /// type information.
    #[must_use]
    pub fn semantic_type_at(&self, file: FileId, offset: usize) -> Option<&Ty> {
        if let Some(occurrence) = self.occurrence_at(file, offset) {
            if !occurrence.ty.is_unknown() {
                return Some(&occurrence.ty);
            }
        }
        if let Some(symbol) = self.symbol_at(file, offset) {
            if !symbol.ty.is_unknown() {
                return Some(&symbol.ty);
            }
        }
        self.type_at(file, offset)
    }

    /// Symbols visible for completion at `offset`, ordered from innermost
    /// lexical declarations outward.
    #[must_use]
    pub fn visible_symbols(&self, file: FileId, offset: usize) -> Vec<&Symbol> {
        let mut result = Vec::new();
        let mut seen = BTreeMap::<String, ()>::new();
        if let Some(scope) = self.scope_at(file, offset) {
            let mut current = Some(scope.id);
            while let Some(scope_id) = current {
                let Some(scope) = self.scope(scope_id) else {
                    break;
                };
                for symbol_id in scope.symbols.iter().rev() {
                    if let Some(symbol) = self.symbol(*symbol_id)
                        && !symbol.name.is_empty()
                        && seen.insert(symbol.name.clone(), ()).is_none()
                    {
                        result.push(symbol);
                    }
                }
                current = scope.parent;
            }
            // Members of the enclosing type and its nested workspace types.
            if let Some(owner) = scope.owner.and_then(|id| self.symbol(id))
                && owner.kind.is_type()
            {
                for symbol in self.symbols.iter().filter(|candidate| {
                    candidate.kind.is_member()
                        && (candidate.owner == Some(owner.id) || candidate.scope == scope.id)
                }) {
                    if !symbol.name.is_empty() && seen.insert(symbol.name.clone(), ()).is_none() {
                        result.push(symbol);
                    }
                }
            }
        }
        for symbol in self.symbols.iter().filter(|symbol| symbol.file == file) {
            if symbol.kind.is_type()
                && !symbol.name.is_empty()
                && seen.insert(symbol.name.clone(), ()).is_none()
            {
                result.push(symbol);
            }
        }
        result
    }
}

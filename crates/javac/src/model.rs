use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use sprocket_cst::{SyntaxKind, SyntaxNode};

pub(crate) const ACC_PUBLIC: u16 = 0x0001;
pub(crate) const ACC_PRIVATE: u16 = 0x0002;
pub(crate) const ACC_PROTECTED: u16 = 0x0004;
pub(crate) const ACC_STATIC: u16 = 0x0008;
pub(crate) const ACC_FINAL: u16 = 0x0010;
pub(crate) const ACC_SUPER: u16 = 0x0020;
pub(crate) const ACC_SYNCHRONIZED: u16 = 0x0020;
pub(crate) const ACC_VOLATILE: u16 = 0x0040;
pub(crate) const ACC_TRANSIENT: u16 = 0x0080;
pub(crate) const ACC_NATIVE: u16 = 0x0100;
pub(crate) const ACC_ABSTRACT: u16 = 0x0400;
pub(crate) const ACC_VARARGS: u16 = 0x0080;
pub(crate) const ACC_BRIDGE: u16 = 0x0040;
pub(crate) const ACC_SYNTHETIC: u16 = 0x1000;
pub(crate) const ACC_INTERFACE: u16 = 0x0200;
pub(crate) const ACC_ANNOTATION: u16 = 0x2000;
pub(crate) const ACC_ENUM: u16 = 0x4000;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum JType {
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
    Object(String),
    Array(Box<JType>),
}

impl JType {
    pub(crate) fn descriptor(&self) -> String {
        match self {
            Self::Void => "V".into(),
            Self::Boolean => "Z".into(),
            Self::Byte => "B".into(),
            Self::Short => "S".into(),
            Self::Char => "C".into(),
            Self::Int => "I".into(),
            Self::Long => "J".into(),
            Self::Float => "F".into(),
            Self::Double => "D".into(),
            Self::Null => "Ljava/lang/Object;".into(),
            Self::Object(name) => format!("L{name};"),
            Self::Array(element) => format!("[{}", element.descriptor()),
        }
    }

    pub(crate) const fn slots(&self) -> u16 {
        match self {
            Self::Long | Self::Double => 2,
            _ => 1,
        }
    }

    pub(crate) const fn is_int_like(&self) -> bool {
        matches!(
            self,
            Self::Boolean | Self::Byte | Self::Short | Self::Char | Self::Int
        )
    }

    pub(crate) const fn is_wide(&self) -> bool {
        matches!(self, Self::Long | Self::Double)
    }

    pub(crate) const fn is_reference(&self) -> bool {
        matches!(self, Self::Object(_) | Self::Array(_) | Self::Null)
    }

    pub(crate) fn class_name(&self) -> Option<&str> {
        match self {
            Self::Object(name) => Some(name),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum ConstValue {
    Integer(i32),
    Long(i64),
    Float(u32),
    Double(u64),
    String(String),
}

#[derive(Debug, Clone)]
pub(crate) enum AnnotationValue {
    Int(i32),
    Long(i64),
    Float(u32),
    Double(u64),
    Char(u16),
    Bool(bool),
    String(String),
    Class(String),
    Enum(String, String),
    Annotation(AnnotationDecl),
    Array(Vec<AnnotationValue>),
}

#[derive(Debug, Clone)]
pub(crate) struct AnnotationDecl {
    pub descriptor: String,
    pub values: Vec<(String, AnnotationValue)>,
}

#[derive(Debug, Clone)]
pub(crate) struct FieldDecl {
    pub name: String,
    pub ty: JType,
    pub flags: u16,
    pub constant: Option<ConstValue>,
    pub signature: Option<String>,
    pub annotations: Vec<AnnotationDecl>,
    pub invisible_annotations: Vec<AnnotationDecl>,
    pub deprecated: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Param {
    pub name: String,
    pub ty: JType,
    pub synthetic: bool,
    pub synthetic_flags: u16,
    pub param_flags: u16,
}

#[derive(Debug, Clone)]
pub(crate) struct BridgeInfo {
    pub target_owner: String,
    pub target_name: String,
    pub target_desc: String,
    pub target_params: Vec<JType>,
    pub target_return_ty: JType,
    pub return_cast: Option<JType>,
    pub is_special: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct MethodDecl {
    pub name: String,
    pub flags: u16,
    pub return_ty: JType,
    pub params: Vec<Param>,
    pub body: Option<Block>,
    pub line: u32,
    pub closing_line: u32,
    pub is_constructor: bool,
    pub synthetic_default: bool,
    pub descriptor: String,
    pub signature: Option<String>,
    pub throws: Vec<String>,
    pub annotations: Vec<AnnotationDecl>,
    pub invisible_annotations: Vec<AnnotationDecl>,
    pub deprecated: bool,
    pub annotation_default: Option<AnnotationValue>,
    pub enum_synthetic: u8,
    pub bridge: Option<BridgeInfo>,
}

#[derive(Debug, Clone)]
pub(crate) struct ClassDecl {
    pub name: String,
    pub internal_name: String,
    pub flags: u16,
    pub super_name: String,
    pub interfaces: Vec<String>,
    pub fields: Vec<FieldDecl>,
    /// Methods and constructors in source order.
    pub methods: Vec<MethodDecl>,
    pub static_init: Vec<InitItem>,
    pub instance_init: Vec<InitItem>,
    pub line: u32,
    pub source_file: String,
    pub package: String,
    pub imports: BTreeMap<String, String>,
    pub wildcard_imports: Vec<String>,
    pub declared: BTreeMap<String, String>,
    pub static_imports: BTreeMap<String, String>,
    pub static_wildcard_imports: Vec<String>,
    pub signature: Option<String>,
    pub annotations: Vec<AnnotationDecl>,
    pub invisible_annotations: Vec<AnnotationDecl>,
    pub deprecated: bool,
    pub outer: Option<String>,
    pub outer_field: Option<String>,
    pub needs_outer_field: bool,
    pub inner_name: Option<String>,
    pub inner_flags: u16,
    pub nest_host: Option<String>,
    pub nest_members: Vec<String>,
    pub enum_constants: Vec<EnumConstantInfo>,
    pub has_assertions: bool,
    pub is_local: bool,
    pub enclosing_method: Option<(String, String, String)>,
}

#[derive(Debug, Clone)]
pub(crate) struct EnumConstantInfo {
    pub name: String,
    pub line: u32,
    pub args: Vec<Expr>,
}

#[derive(Debug, Clone)]
pub(crate) enum InitItem {
    Field {
        name: String,
        ty: JType,
        expr: Expr,
        line: u32,
    },
    Block(Block),
}

#[derive(Debug, Clone)]
pub(crate) struct Block {
    pub statements: Vec<Stmt>,
    pub closing_line: u32,
}

#[derive(Debug, Clone)]
pub(crate) enum Stmt {
    Block(Block),
    LocalVar {
        ty: JType,
        declarations: Vec<LocalDeclaration>,
        line: u32,
    },
    Expr {
        expr: Expr,
        line: u32,
    },
    Return {
        value: Option<Expr>,
        line: u32,
    },
    If {
        cond: Expr,
        then_branch: Box<Stmt>,
        else_branch: Option<Box<Stmt>>,
        line: u32,
    },
    While {
        cond: Expr,
        body: Box<Stmt>,
        line: u32,
    },
    DoWhile {
        body: Box<Stmt>,
        cond: Expr,
        line: u32,
    },
    For {
        init: Vec<Stmt>,
        cond: Option<Expr>,
        update: Vec<Expr>,
        body: Box<Stmt>,
        line: u32,
    },
    EnhancedFor {
        var_name: String,
        var_ty: JType,
        iterable: Expr,
        body: Box<Stmt>,
        line: u32,
    },
    Break {
        line: u32,
    },
    Continue {
        line: u32,
    },
    Throw {
        value: Expr,
        line: u32,
    },
    Try {
        resources: Vec<ResourceDecl>,
        body: Block,
        catches: Vec<CatchClause>,
        finally: Option<Block>,
        end_line: u32,
        line: u32,
    },
    Switch {
        selector: Expr,
        cases: Vec<SwitchCaseDecl>,
        line: u32,
    },
    Assert {
        cond: Expr,
        message: Option<Expr>,
        line: u32,
    },
    Empty,
}

#[derive(Debug, Clone)]
pub(crate) struct SwitchCaseDecl {
    pub labels: Vec<Option<Expr>>,
    pub statements: Vec<Stmt>,
}

#[derive(Debug, Clone)]
pub(crate) struct ResourceDecl {
    pub ty: Option<JType>,
    pub name: Option<String>,
    pub init: Option<Expr>,
    pub line: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct CatchClause {
    pub ty: JType,
    pub name: String,
    pub body: Block,
    pub line: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct LocalDeclaration {
    pub name: String,
    pub dims: usize,
    pub init: Option<Expr>,
    pub line: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnaryOp {
    Plus,
    Minus,
    Not,
    BitNot,
    PreInc,
    PreDec,
    PostInc,
    PostDec,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Shl,
    Shr,
    Ushr,
    And,
    Or,
    Xor,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    AndAnd,
    OrOr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AssignOp {
    Assign,
    AddAssign,
    SubAssign,
    MulAssign,
    DivAssign,
    RemAssign,
    AndAssign,
    OrAssign,
    XorAssign,
    ShlAssign,
    ShrAssign,
    UshrAssign,
}

#[derive(Debug, Clone)]
pub(crate) enum Expr {
    IntLit(i32, u32),
    LongLit(i64, u32),
    FloatLit(u32, u32),
    DoubleLit(u64, u32),
    CharLit(u16, u32),
    BoolLit(bool, u32),
    StringLit(String, u32),
    NullLit(u32),
    Name(String, u32),
    This(u32),
    Super(u32),
    QualifiedThis(String, u32),
    QualifiedSuper(String, u32),
    Field {
        receiver: Box<Expr>,
        name: String,
        line: u32,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
        line: u32,
    },
    New {
        receiver: Option<Box<Expr>>,
        type_name: String,
        args: Vec<Expr>,
        line: u32,
    },
    ClassLit {
        ty: JType,
        line: u32,
    },
    NewArray {
        element: JType,
        dims: Vec<Option<Expr>>,
        init: Option<Vec<Expr>>,
        line: u32,
    },
    ArrayAccess {
        array: Box<Expr>,
        index: Box<Expr>,
        line: u32,
    },
    ArrayInit {
        elements: Vec<Expr>,
        line: u32,
    },
    Instanceof {
        value: Box<Expr>,
        ty: JType,
        line: u32,
    },
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
        line: u32,
    },
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        line: u32,
    },
    Assign {
        op: AssignOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
        line: u32,
    },
    Ternary {
        cond: Box<Expr>,
        then_expr: Box<Expr>,
        else_expr: Box<Expr>,
        line: u32,
    },
    Cast {
        ty: JType,
        expr: Box<Expr>,
        line: u32,
    },
}

impl Expr {
    pub(crate) const fn line(&self) -> u32 {
        match self {
            Self::IntLit(_, line)
            | Self::LongLit(_, line)
            | Self::FloatLit(_, line)
            | Self::DoubleLit(_, line)
            | Self::CharLit(_, line)
            | Self::BoolLit(_, line)
            | Self::StringLit(_, line)
            | Self::NullLit(line)
            | Self::Name(_, line)
            | Self::This(line)
            | Self::Super(line)
            | Self::QualifiedThis(_, line)
            | Self::QualifiedSuper(_, line)
            | Self::Field { line, .. }
            | Self::Call { line, .. }
            | Self::New { line, .. }
            | Self::ClassLit { line, .. }
            | Self::NewArray { line, .. }
            | Self::ArrayAccess { line, .. }
            | Self::ArrayInit { line, .. }
            | Self::Instanceof { line, .. }
            | Self::Unary { line, .. }
            | Self::Binary { line, .. }
            | Self::Assign { line, .. }
            | Self::Ternary { line, .. }
            | Self::Cast { line, .. } => *line,
        }
    }
}

pub(crate) struct TypeResolver {
    pub package: String,
    pub imports: BTreeMap<String, String>,
    pub wildcard_imports: Vec<String>,
    pub declared: BTreeMap<String, String>,
    pub annotation_retention: BTreeMap<String, u8>,
    pub static_imports: BTreeMap<String, String>,
    pub static_wildcard_imports: Vec<String>,
    pub array_annotation_elements: BTreeSet<String>,
    pub interface_types: BTreeSet<String>,
    pub repeatable_containers: BTreeMap<String, String>,
}

impl TypeResolver {
    pub(crate) fn new() -> Self {
        Self {
            package: String::new(),
            imports: BTreeMap::new(),
            wildcard_imports: Vec::new(),
            declared: BTreeMap::new(),
            annotation_retention: BTreeMap::new(),
            static_imports: BTreeMap::new(),
            static_wildcard_imports: Vec::new(),
            array_annotation_elements: BTreeSet::new(),
            interface_types: BTreeSet::new(),
            repeatable_containers: BTreeMap::new(),
        }
    }

    pub(crate) fn resolve_name(&self, name: &str) -> String {
        resolve_type_name(
            &self.imports,
            &self.wildcard_imports,
            &self.package,
            &self.declared,
            name,
        )
        .unwrap_or_else(|| name.to_string())
    }
}

fn java_lang_class(name: &str) -> Option<String> {
    let known = matches!(
        name,
        "String"
            | "Object"
            | "System"
            | "Math"
            | "Integer"
            | "Long"
            | "Double"
            | "Float"
            | "Boolean"
            | "Character"
            | "Byte"
            | "Short"
            | "StringBuilder"
            | "StringBuffer"
            | "CharSequence"
            | "Number"
            | "Class"
            | "Enum"
            | "Record"
            | "Throwable"
            | "Exception"
            | "RuntimeException"
            | "Error"
            | "AssertionError"
            | "Void"
            | "Runnable"
            | "Thread"
            | "Comparable"
            | "Iterable"
            | "Cloneable"
            | "AutoCloseable"
            | "ClassLoader"
            | "IllegalArgumentException"
            | "IllegalStateException"
            | "NullPointerException"
            | "UnsupportedOperationException"
            | "IndexOutOfBoundsException"
            | "ArrayIndexOutOfBoundsException"
            | "StringIndexOutOfBoundsException"
            | "ArithmeticException"
            | "ClassCastException"
            | "NumberFormatException"
            | "SecurityException"
            | "StackOverflowError"
            | "OutOfMemoryError"
            | "Override"
            | "Deprecated"
            | "SuppressWarnings"
            | "FunctionalInterface"
            | "SafeVarargs"
    );
    known.then(|| format!("java/lang/{name}"))
}

pub(crate) fn resolve_type_name(
    imports: &BTreeMap<String, String>,
    wildcard_imports: &[String],
    package: &str,
    declared: &BTreeMap<String, String>,
    name: &str,
) -> Option<String> {
    if let Some(internal) = declared.get(name) {
        return Some(internal.clone());
    }
    if let Some(imported) = imports.get(name) {
        return Some(imported.replace('.', "/"));
    }
    if name.contains('.') {
        let parts: Vec<&str> = name.split('.').collect();
        let first_upper = parts
            .iter()
            .position(|part| part.chars().next().is_some_and(char::is_uppercase));
        if let Some(position) = first_upper {
            if position == 0 {
                let base = resolve_simple_type_name(
                    imports,
                    wildcard_imports,
                    package,
                    declared,
                    parts[0],
                )?;
                let rest_dollar = parts[1..].join("$");
                let nested = format!("{base}${rest_dollar}");
                if crate::jdk_lookup::class_exists(&nested)
                    || declared.values().any(|value| value == &nested)
                {
                    return Some(nested);
                }
                return Some(format!("{base}/{}", parts[1..].join("/")));
            }
            let package_part = parts[..position].join("/");
            let type_part = parts[position..].join("$");
            return Some(format!("{package_part}/{type_part}"));
        }
        return Some(name.replace('.', "/"));
    }
    resolve_simple_type_name(imports, wildcard_imports, package, declared, name)
}

fn resolve_simple_type_name(
    imports: &BTreeMap<String, String>,
    wildcard_imports: &[String],
    package: &str,
    declared: &BTreeMap<String, String>,
    name: &str,
) -> Option<String> {
    if let Some(imported) = imports.get(name) {
        return Some(imported.replace('.', "/"));
    }
    if let Some(internal) = declared.get(name) {
        return Some(internal.clone());
    }
    if !package.is_empty() {
        let candidate = format!("{}/{}", package.replace('.', "/"), name);
        if declared.values().any(|value| value == &candidate) {
            return Some(candidate);
        }
    }
    if let Some(lang) = java_lang_class(name) {
        return Some(lang);
    }
    if let Some(resolved) = crate::jdk_lookup::resolve_simple_class(name, wildcard_imports) {
        return Some(resolved);
    }
    for prefix in wildcard_imports {
        if !prefix.is_empty() {
            return Some(format!("{}/{}", prefix.replace('.', "/"), name));
        }
    }
    None
}

pub(crate) struct LineMap {
    starts: Vec<usize>,
}

impl LineMap {
    pub(crate) fn new(source: &str) -> Self {
        let mut starts = vec![0usize];
        for (index, byte) in source.bytes().enumerate() {
            if byte == b'\n' {
                starts.push(index + 1);
            }
        }
        Self { starts }
    }

    pub(crate) fn line(&self, offset: usize) -> u32 {
        let index = self
            .starts
            .partition_point(|&start| start <= offset)
            .saturating_sub(1);
        (index + 1) as u32
    }
}

pub(crate) struct ExtractContext<'a> {
    pub source_name: &'a str,
    pub lines: &'a LineMap,
    pub resolver: &'a TypeResolver,
    pub errors: &'a mut Vec<ModelError>,
    pub type_var_names: Vec<String>,
    pub type_var_erasures: BTreeMap<String, JType>,
    pub source: &'a str,
    pub current_class: String,
    pub current_nest_root: String,
    pub current_method: Option<(String, String, bool)>,
    pub local_class_counts: BTreeMap<String, usize>,
    pub local_classes: Vec<ClassDecl>,
    pub local_types: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
pub(crate) struct ModelError {
    pub file: String,
    pub line: u32,
    pub column: u32,
    pub message: String,
}

impl ExtractContext<'_> {
    fn error(&mut self, node: &SyntaxNode, message: impl Into<String>) {
        let offset = node.range().start();
        self.errors.push(ModelError {
            file: self.source_name.to_string(),
            line: self.lines.line(offset),
            column: 1,
            message: message.into(),
        });
    }
}

pub(crate) fn collect_type_names(
    root: &SyntaxNode,
    package: &str,
    declared: &mut BTreeMap<String, String>,
) {
    let prefix = if package.is_empty() {
        String::new()
    } else {
        format!("{}/", package.replace('.', "/"))
    };
    for child in root.children() {
        let Some(node) = child.as_node() else {
            continue;
        };
        if node.kind() == SyntaxKind::TypeDecl {
            collect_type_decl_names(node, &prefix, "", declared);
        }
    }
}

fn collect_type_decl_names(
    node: &SyntaxNode,
    prefix: &str,
    source_path: &str,
    declared: &mut BTreeMap<String, String>,
) {
    let Some(concrete) = node.first_child_node() else {
        return;
    };
    if !matches!(
        concrete.kind(),
        SyntaxKind::ClassDecl
            | SyntaxKind::InterfaceDecl
            | SyntaxKind::EnumDecl
            | SyntaxKind::RecordDecl
            | SyntaxKind::AnnotationTypeDecl
    ) {
        return;
    }
    let Some(name) = concrete.child_token(SyntaxKind::Ident) else {
        return;
    };
    let simple = name.text().to_string();
    let internal = if source_path.is_empty() {
        format!("{prefix}{simple}")
    } else {
        format!("{prefix}{}${simple}", source_path.replace('.', "$"))
    };
    declared.insert(simple.clone(), internal.clone());
    if !source_path.is_empty() {
        declared.insert(format!("{source_path}.{simple}"), internal.clone());
    }
    let body = concrete
        .child_node(SyntaxKind::ClassBody)
        .or_else(|| concrete.child_node(SyntaxKind::EnumBody));
    let Some(body) = body else {
        return;
    };
    let next_path = if source_path.is_empty() {
        simple
    } else {
        format!("{source_path}.{simple}")
    };
    for member in body.children_nodes(SyntaxKind::Member) {
        if let Some(member_node) = member.first_child_node()
            && member_node.kind() == SyntaxKind::TypeDecl
        {
            collect_type_decl_names(member_node, prefix, &next_path, declared);
        }
    }
}

struct NestedOuter {
    internal: String,
    nest_root: String,
    parent_is_interface: bool,
    local: bool,
    local_index: usize,
    enclosing_method: Option<(String, String)>,
    enclosing_static: bool,
}

pub(crate) fn extract_compilation_unit(
    root: &SyntaxNode,
    source_name: &str,
    source_text: &str,
    resolver: &TypeResolver,
    lines: &LineMap,
    errors: &mut Vec<ModelError>,
) -> Vec<ClassDecl> {
    let package_name = root
        .child_node(SyntaxKind::PackageDecl)
        .and_then(|package| package.child_node(SyntaxKind::QualifiedName))
        .map_or_else(String::new, |name| non_trivia_text(&name));
    let source_file = source_name
        .rsplit('/')
        .next()
        .unwrap_or(source_name)
        .to_string();
    let mut classes = Vec::new();
    for child in root.children() {
        let Some(node) = child.as_node() else {
            continue;
        };
        if node.kind() != SyntaxKind::TypeDecl {
            continue;
        }
        let Some(concrete) = node.first_child_node() else {
            continue;
        };
        if !matches!(
            concrete.kind(),
            SyntaxKind::ClassDecl
                | SyntaxKind::InterfaceDecl
                | SyntaxKind::AnnotationTypeDecl
                | SyntaxKind::EnumDecl
        ) {
            errors.push(ModelError {
                file: source_name.to_string(),
                line: lines.line(concrete.range().start()),
                column: 1,
                message: format!(
                    "unsupported type declaration `{:?}` (only classes and interfaces are supported)",
                    concrete.kind()
                ),
            });
            continue;
        }
        let mut ctx = ExtractContext {
            source_name,
            lines,
            resolver,
            errors,
            type_var_names: Vec::new(),
            type_var_erasures: BTreeMap::new(),
            source: source_text,
            current_class: String::new(),
            current_nest_root: String::new(),
            current_method: None,
            local_class_counts: BTreeMap::new(),
            local_classes: Vec::new(),
            local_types: BTreeMap::new(),
        };
        let mut nested = Vec::new();
        let extracted = match concrete.kind() {
            SyntaxKind::ClassDecl => extract_class(
                concrete,
                &package_name,
                &source_file,
                None,
                &mut ctx,
                &mut nested,
            ),
            SyntaxKind::EnumDecl => extract_enum(
                concrete,
                &package_name,
                &source_file,
                None,
                &mut ctx,
                &mut nested,
            ),
            _ => extract_interface(
                concrete,
                &package_name,
                &source_file,
                concrete.kind() == SyntaxKind::AnnotationTypeDecl,
                None,
                &mut ctx,
                &mut nested,
            ),
        };
        let local_classes = core::mem::take(&mut ctx.local_classes);
        nested.extend(local_classes);
        if let Some(mut class) = extracted {
            let mut members: Vec<String> = nested
                .iter()
                .filter(|child| child.nest_host.as_deref() == Some(class.internal_name.as_str()))
                .map(|child| child.internal_name.clone())
                .collect();
            members.reverse();
            class.nest_members = members;
            classes.push(class);
            classes.extend(nested);
        }
    }
    if classes.is_empty()
        && let Some(package_node) = root.child_node(SyntaxKind::PackageDecl)
    {
        let mut ctx = ExtractContext {
            source_name,
            lines,
            resolver,
            errors,
            type_var_names: Vec::new(),
            type_var_erasures: BTreeMap::new(),
            source: source_text,
            current_class: String::new(),
            current_nest_root: String::new(),
            current_method: None,
            local_class_counts: BTreeMap::new(),
            local_classes: Vec::new(),
            local_types: BTreeMap::new(),
        };
        let mut visible = Vec::new();
        let mut invisible = Vec::new();
        let mut deprecated = false;
        for annotation in root.children_nodes(SyntaxKind::Annotation) {
            if let Some(decl) = extract_annotation_decl(&annotation, &mut ctx) {
                if decl.descriptor == "Ljava/lang/Deprecated;" {
                    deprecated = true;
                }
                let internal = decl
                    .descriptor
                    .strip_prefix('L')
                    .and_then(|text| text.strip_suffix(';'))
                    .unwrap_or(&decl.descriptor)
                    .to_string();
                match annotation_retention(ctx.resolver, &internal) {
                    0 => {}
                    1 => invisible.push(decl),
                    _ => visible.push(decl),
                }
            }
        }
        let prefix = if package_name.is_empty() {
            String::new()
        } else {
            format!("{}/", package_name.replace('.', "/"))
        };
        let internal_name = format!("{prefix}package-info");
        let line = ctx.lines.line(package_node.range().start());
        classes.push(ClassDecl {
            name: "package-info".into(),
            internal_name,
            flags: ACC_INTERFACE | ACC_ABSTRACT | ACC_SYNTHETIC,
            super_name: "java/lang/Object".into(),
            interfaces: Vec::new(),
            fields: Vec::new(),
            methods: Vec::new(),
            static_init: Vec::new(),
            instance_init: Vec::new(),
            line,
            source_file: source_file.clone(),
            package: ctx.resolver.package.clone(),
            imports: ctx.resolver.imports.clone(),
            wildcard_imports: ctx.resolver.wildcard_imports.clone(),
            declared: ctx.resolver.declared.clone(),
            static_imports: ctx.resolver.static_imports.clone(),
            static_wildcard_imports: ctx.resolver.static_wildcard_imports.clone(),
            signature: None,
            annotations: visible,
            invisible_annotations: invisible,
            deprecated,
            outer: None,
            outer_field: None,
            needs_outer_field: false,
            inner_name: None,
            inner_flags: 0,
            nest_host: None,
            nest_members: Vec::new(),
            enum_constants: Vec::new(),
            has_assertions: false,
            is_local: false,
            enclosing_method: None,
        });
    }
    classes
}

pub(crate) fn collect_annotation_retentions(
    root: &SyntaxNode,
    resolver: &TypeResolver,
) -> BTreeMap<String, u8> {
    let mut result = BTreeMap::new();
    for node in root.descendants() {
        if node.kind() != SyntaxKind::AnnotationTypeDecl {
            continue;
        }
        let Some(name) = node.child_token(SyntaxKind::Ident) else {
            continue;
        };
        let internal = resolver.resolve_name(name.text());
        let mut retention = 1u8;
        for modifier in node.children_nodes(SyntaxKind::Modifier) {
            let Some(annotation) = modifier.child_node(SyntaxKind::Annotation) else {
                continue;
            };
            let annotation_name = annotation
                .child_node(SyntaxKind::QualifiedName)
                .map_or_else(String::new, |name| non_trivia_text(&name));
            let resolved = resolver.resolve_name(&annotation_name);
            if !resolved.ends_with("/Retention") && annotation_name != "Retention" {
                continue;
            }
            for token in annotation.descendant_tokens() {
                match token.text() {
                    "SOURCE" => retention = 0,
                    "CLASS" => retention = 1,
                    "RUNTIME" => retention = 2,
                    _ => {}
                }
            }
        }
        result.insert(internal, retention);
    }
    result
}

pub(crate) fn collect_array_annotation_elements(
    root: &SyntaxNode,
    resolver: &TypeResolver,
) -> BTreeSet<String> {
    let mut result = BTreeSet::new();
    for node in root.descendants() {
        if node.kind() != SyntaxKind::AnnotationTypeDecl {
            continue;
        }
        let Some(name) = node.child_token(SyntaxKind::Ident) else {
            continue;
        };
        let internal = resolver.resolve_name(name.text());
        let descriptor = format!("L{internal};");
        let Some(body) = node.child_node(SyntaxKind::ClassBody) else {
            continue;
        };
        for member in body.children_nodes(SyntaxKind::Member) {
            let Some(method) = member.first_child_node() else {
                continue;
            };
            if method.kind() != SyntaxKind::MethodDecl {
                continue;
            }
            let Some(method_name) = method.child_token(SyntaxKind::Ident) else {
                continue;
            };
            let Some(type_ref) = method.child_node(SyntaxKind::TypeRef) else {
                continue;
            };
            let concrete = type_ref_concrete(&type_ref);
            if concrete.kind() == SyntaxKind::ArrayType {
                result.insert(format!("{}|{}", descriptor, method_name.text()));
            }
        }
    }
    for (descriptor, member) in [
        ("Ljava/lang/annotation/Target;", "value"),
        (
            "Ljavax/annotation/processing/SupportedAnnotationTypes;",
            "value",
        ),
        ("Ljavax/annotation/processing/SupportedOptions;", "value"),
        ("Ljava/lang/SuppressWarnings;", "value"),
    ] {
        result.insert(format!("{descriptor}|{member}"));
    }
    result
}

pub(crate) fn collect_interface_types(
    root: &SyntaxNode,
    resolver: &TypeResolver,
) -> BTreeSet<String> {
    let mut result = BTreeSet::new();
    for node in root.descendants() {
        if node.kind() != SyntaxKind::TypeDecl {
            continue;
        }
        let Some(concrete) = node.first_child_node() else {
            continue;
        };
        if !matches!(
            concrete.kind(),
            SyntaxKind::InterfaceDecl | SyntaxKind::AnnotationTypeDecl
        ) {
            continue;
        }
        if let Some(name) = concrete.child_token(SyntaxKind::Ident) {
            result.insert(resolver.resolve_name(name.text()));
        }
    }
    result
}

pub(crate) fn collect_repeatable_containers(
    root: &SyntaxNode,
    resolver: &TypeResolver,
) -> BTreeMap<String, String> {
    let mut result = BTreeMap::new();
    for node in root.descendants() {
        if node.kind() != SyntaxKind::AnnotationTypeDecl {
            continue;
        }
        let Some(name) = node.child_token(SyntaxKind::Ident) else {
            continue;
        };
        let contained = format!("L{};", resolver.resolve_name(name.text()));
        for modifier in node.children_nodes(SyntaxKind::Modifier) {
            let Some(annotation) = modifier.child_node(SyntaxKind::Annotation) else {
                continue;
            };
            let annotation_name = annotation
                .child_node(SyntaxKind::QualifiedName)
                .map_or_else(String::new, |name| non_trivia_text(&name));
            if !resolver
                .resolve_name(&annotation_name)
                .ends_with("/Repeatable")
                && annotation_name != "Repeatable"
            {
                continue;
            }
            for descendant in annotation.descendants() {
                if descendant.kind() != SyntaxKind::ClassLiteralExpr {
                    continue;
                }
                let Some(type_ref) = descendant.child_node(SyntaxKind::TypeRef) else {
                    continue;
                };
                let container_name = type_ref_concrete(&type_ref);
                if container_name.kind() == SyntaxKind::NamedType {
                    let name = container_name
                        .child_node(SyntaxKind::QualifiedName)
                        .map_or_else(String::new, |name| non_trivia_text(&name));
                    let container = format!("L{};", resolver.resolve_name(&name));
                    result.insert(contained.clone(), container);
                }
            }
        }
    }
    result
}

fn group_repeatable_annotations(
    annotations: Vec<AnnotationDecl>,
    ctx: &ExtractContext<'_>,
) -> Vec<AnnotationDecl> {
    if annotations.len() < 2 || ctx.resolver.repeatable_containers.is_empty() {
        return annotations;
    }
    let mut result = Vec::new();
    let mut index = 0;
    while index < annotations.len() {
        let annotation = &annotations[index];
        if let Some(container) = ctx
            .resolver
            .repeatable_containers
            .get(&annotation.descriptor)
        {
            let count = annotations[index..]
                .iter()
                .filter(|item| item.descriptor == annotation.descriptor)
                .count();
            if count > 1 {
                let mut items = Vec::new();
                let mut cursor = index;
                while cursor < annotations.len() {
                    if annotations[cursor].descriptor == annotation.descriptor {
                        items.push(AnnotationValue::Annotation(annotations[cursor].clone()));
                    }
                    cursor += 1;
                }
                result.push(AnnotationDecl {
                    descriptor: container.clone(),
                    values: alloc::vec![(String::from("value"), AnnotationValue::Array(items),)],
                });
                index = cursor;
                continue;
            }
        }
        result.push(annotation.clone());
        index += 1;
    }
    result
}

fn has_deprecated_doc_comment(source: &str, offset: usize) -> bool {
    let bytes = source.as_bytes();
    let mut end = offset.min(bytes.len());
    while end > 0 && bytes[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    if end < 2 || bytes[end - 2] != b'*' || bytes[end - 1] != b'/' {
        return false;
    }
    let mut start = end - 2;
    while start >= 2 {
        if bytes[start - 2] == b'/' && bytes[start - 1] == b'*' {
            let comment = &source[start - 2..end];
            return comment.starts_with("/**") && comment.contains("@deprecated");
        }
        start -= 1;
    }
    false
}

fn annotation_retention(resolver: &TypeResolver, internal: &str) -> u8 {
    if let Some(value) = resolver.annotation_retention.get(internal) {
        return *value;
    }
    match internal {
        "java/lang/Override"
        | "java/lang/SuppressWarnings"
        | "java/lang/Native"
        | "jdk/internal/vm/annotation/ForceInline"
        | "jdk/internal/vm/annotation/DontInline" => 0,
        _ => 2,
    }
}

fn extract_annotations(
    node: &SyntaxNode,
    ctx: &mut ExtractContext<'_>,
) -> (Vec<AnnotationDecl>, Vec<AnnotationDecl>, bool) {
    let mut visible = Vec::new();
    let mut invisible = Vec::new();
    let mut deprecated = false;
    for modifier in node.children_nodes(SyntaxKind::Modifier) {
        let Some(annotation) = modifier.child_node(SyntaxKind::Annotation) else {
            continue;
        };
        let Some(decl) = extract_annotation_decl(&annotation, ctx) else {
            continue;
        };
        if decl.descriptor == "Ljava/lang/Deprecated;" {
            deprecated = true;
        }
        let internal = decl
            .descriptor
            .strip_prefix('L')
            .and_then(|text| text.strip_suffix(';'))
            .unwrap_or(&decl.descriptor)
            .to_string();
        match annotation_retention(ctx.resolver, &internal) {
            0 => {}
            1 => invisible.push(decl),
            _ => visible.push(decl),
        }
    }
    (
        group_repeatable_annotations(visible, ctx),
        group_repeatable_annotations(invisible, ctx),
        deprecated,
    )
}

fn extract_annotation_decl(
    node: &SyntaxNode,
    ctx: &mut ExtractContext<'_>,
) -> Option<AnnotationDecl> {
    let name = node
        .child_node(SyntaxKind::QualifiedName)
        .map_or_else(String::new, |name| non_trivia_text(&name));
    let internal = ctx.resolver.resolve_name(&name);
    let descriptor = format!("L{internal};");
    let mut values = Vec::new();
    if let Some(args) = node.child_node(SyntaxKind::AnnotationArgs)
        && let Some(list) = args.child_node(SyntaxKind::AnnotationValueList)
    {
        for value_node in list.children_nodes(SyntaxKind::AnnotationValue) {
            let mut element_name = value_node
                .child_token(SyntaxKind::Ident)
                .map_or_else(|| "value".to_string(), |token| token.text().to_string());
            let Some(inner) = value_node.first_child_node() else {
                continue;
            };
            let value = match inner.kind() {
                SyntaxKind::Annotation => {
                    extract_annotation_decl(inner, ctx).map(AnnotationValue::Annotation)
                }
                SyntaxKind::ArrayInit => {
                    Some(AnnotationValue::Array(extract_annotation_array(inner, ctx)))
                }
                SyntaxKind::Expr => extract_expr(inner, ctx).and_then(|expr| {
                    if let Expr::Assign {
                        op: AssignOp::Assign,
                        lhs,
                        rhs,
                        ..
                    } = expr
                    {
                        if let Expr::Name(name, _) = lhs.as_ref() {
                            element_name = name.clone();
                        }
                        eval_annotation_expr(&rhs, ctx)
                    } else {
                        eval_annotation_expr(&expr, ctx)
                    }
                }),
                _ => None,
            };
            if let Some(value) = value {
                values.push((element_name, value));
            }
        }
    }
    for (name, value) in &mut values {
        let key = format!("{descriptor}|{name}");
        if ctx.resolver.array_annotation_elements.contains(&key)
            && !matches!(value, AnnotationValue::Array(_))
        {
            let inner = value.clone();
            *value = AnnotationValue::Array(vec![inner]);
        }
    }
    Some(AnnotationDecl { descriptor, values })
}

fn extract_annotation_array(
    node: &SyntaxNode,
    ctx: &mut ExtractContext<'_>,
) -> Vec<AnnotationValue> {
    let mut values = Vec::new();
    let Some(list) = node.child_node(SyntaxKind::ArrayInitList) else {
        return values;
    };
    for element in list.children_nodes(SyntaxKind::ArrayInitElement) {
        let Some(inner) = element.first_child_node() else {
            continue;
        };
        let value = match inner.kind() {
            SyntaxKind::ArrayInit => {
                Some(AnnotationValue::Array(extract_annotation_array(inner, ctx)))
            }
            SyntaxKind::Annotation => {
                extract_annotation_decl(inner, ctx).map(AnnotationValue::Annotation)
            }
            _ => extract_expr(inner, ctx).and_then(|expr| eval_annotation_expr(&expr, ctx)),
        };
        if let Some(value) = value {
            values.push(value);
        }
    }
    values
}

fn class_literal_class_name(ty: &JType) -> String {
    match ty {
        JType::Object(name) => format!("L{name};"),
        other => other.descriptor(),
    }
}

fn expr_has_long(expr: &Expr) -> bool {
    match expr {
        Expr::LongLit(..) => true,
        Expr::Unary { expr, .. } | Expr::Cast { expr, .. } => expr_has_long(expr),
        Expr::Binary { lhs, rhs, .. } => expr_has_long(lhs) || expr_has_long(rhs),
        _ => false,
    }
}

fn expr_is_float(expr: &Expr) -> bool {
    match expr {
        Expr::FloatLit(..) => true,
        Expr::Cast {
            ty: JType::Float, ..
        } => true,
        Expr::Unary { expr, .. } => expr_is_float(expr),
        Expr::Binary {
            lhs,
            rhs,
            op: BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem,
            ..
        } => expr_is_float(lhs) || expr_is_float(rhs),
        _ => false,
    }
}

fn expr_is_double(expr: &Expr) -> bool {
    match expr {
        Expr::DoubleLit(..) => true,
        Expr::Cast {
            ty: JType::Double, ..
        } => true,
        Expr::Unary { expr, .. } => expr_is_double(expr),
        Expr::Binary {
            lhs,
            rhs,
            op: BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem,
            ..
        } => expr_is_double(lhs) || expr_is_double(rhs),
        _ => false,
    }
}

fn eval_annotation_expr(expr: &Expr, ctx: &ExtractContext<'_>) -> Option<AnnotationValue> {
    match expr {
        Expr::BoolLit(value, _) => Some(AnnotationValue::Bool(*value)),
        Expr::CharLit(value, _) => Some(AnnotationValue::Char(*value)),
        Expr::StringLit(value, _) => Some(AnnotationValue::String(value.clone())),
        Expr::IntLit(value, _) => Some(AnnotationValue::Int(*value)),
        Expr::LongLit(value, _) => Some(AnnotationValue::Long(*value)),
        Expr::FloatLit(bits, _) => Some(AnnotationValue::Float(*bits)),
        Expr::DoubleLit(bits, _) => Some(AnnotationValue::Double(*bits)),
        Expr::ClassLit { ty, .. } => Some(AnnotationValue::Class(class_literal_class_name(ty))),
        Expr::Name(name, _) => match name.as_str() {
            "RUNTIME" | "CLASS" | "SOURCE" => Some(AnnotationValue::Enum(
                "Ljava/lang/annotation/RetentionPolicy;".into(),
                name.clone(),
            )),
            _ => None,
        },
        Expr::Field { receiver, name, .. } => {
            if let Expr::Name(root, _) = receiver.as_ref() {
                let internal = ctx.resolver.resolve_name(root);
                Some(AnnotationValue::Enum(format!("L{internal};"), name.clone()))
            } else {
                None
            }
        }
        Expr::Unary { op, expr, .. } => {
            if expr_is_double(expr) && matches!(op, UnaryOp::Plus | UnaryOp::Minus) {
                let value = eval_double(expr)?;
                let value = if matches!(op, UnaryOp::Minus) {
                    -value
                } else {
                    value
                };
                return Some(AnnotationValue::Double(value.to_bits()));
            }
            if expr_is_float(expr) && matches!(op, UnaryOp::Plus | UnaryOp::Minus) {
                let value = eval_float(expr)?;
                let value = if matches!(op, UnaryOp::Minus) {
                    -value
                } else {
                    value
                };
                return Some(AnnotationValue::Float(value.to_bits()));
            }
            let value = eval_int(expr)?;
            let value = match op {
                UnaryOp::Plus => value,
                UnaryOp::Minus => value.wrapping_neg(),
                UnaryOp::BitNot => !value,
                UnaryOp::Not => i64::from(value == 0),
                _ => return None,
            };
            if expr_has_long(expr) {
                Some(AnnotationValue::Long(value))
            } else {
                Some(AnnotationValue::Int(value as i32))
            }
        }
        Expr::ArrayInit { elements, .. } => Some(AnnotationValue::Array(
            elements
                .iter()
                .filter_map(|element| eval_annotation_expr(element, ctx))
                .collect(),
        )),
        Expr::Binary { op, lhs, rhs, .. } if *op == BinOp::Add => {
            if let Some(value) = eval_string(expr) {
                return Some(AnnotationValue::String(value));
            }
            if expr_is_double(expr) {
                let value = eval_double(expr)?;
                return Some(AnnotationValue::Double(value.to_bits()));
            }
            if expr_is_float(expr) {
                let value = eval_float(expr)?;
                return Some(AnnotationValue::Float(value.to_bits()));
            }
            let value = eval_int(expr)?;
            if expr_has_long(expr) {
                Some(AnnotationValue::Long(value))
            } else {
                Some(AnnotationValue::Int(value as i32))
            }
        }
        Expr::Binary { .. } => {
            if expr_is_double(expr) {
                let value = eval_double(expr)?;
                return Some(AnnotationValue::Double(value.to_bits()));
            }
            if expr_is_float(expr) {
                let value = eval_float(expr)?;
                return Some(AnnotationValue::Float(value.to_bits()));
            }
            let value = eval_int(expr)?;
            if expr_has_long(expr) {
                Some(AnnotationValue::Long(value))
            } else {
                Some(AnnotationValue::Int(value as i32))
            }
        }
        Expr::Cast { ty, expr, .. } => {
            let inner = eval_annotation_expr(expr, ctx)?;
            match ty {
                JType::Int | JType::Short | JType::Byte | JType::Char => match inner {
                    AnnotationValue::Int(v) => Some(AnnotationValue::Int(v)),
                    AnnotationValue::Char(v) => Some(AnnotationValue::Int(i32::from(v))),
                    AnnotationValue::Long(v) => Some(AnnotationValue::Int(v as i32)),
                    _ => None,
                },
                _ => Some(inner),
            }
        }
        _ => None,
    }
}

fn extract_annotation_default(
    node: &SyntaxNode,
    ctx: &mut ExtractContext<'_>,
) -> Option<AnnotationValue> {
    // Parser stores the default value after `default` as an Annotation, Expr,
    // or ArrayInit child following the `default` keyword. Find the last such
    // child after the parameter list.
    let mut found_default = false;
    for child in node.children() {
        if let Some(token) = child.as_token() {
            if token.kind() == SyntaxKind::KwDefault {
                found_default = true;
            }
            continue;
        }
        if !found_default {
            continue;
        }
        let Some(inner) = child.as_node() else {
            continue;
        };
        match inner.kind() {
            SyntaxKind::Annotation => {
                return extract_annotation_decl(inner, ctx).map(AnnotationValue::Annotation);
            }
            SyntaxKind::ArrayInit => {
                return Some(AnnotationValue::Array(extract_annotation_array(inner, ctx)));
            }
            SyntaxKind::Expr => {
                return extract_expr(inner, ctx).and_then(|expr| eval_annotation_expr(&expr, ctx));
            }
            _ => {}
        }
        break;
    }
    None
}

fn extract_class(
    node: &SyntaxNode,
    package: &str,
    source_file: &str,
    outer: Option<&NestedOuter>,
    ctx: &mut ExtractContext<'_>,
    nested_classes: &mut Vec<ClassDecl>,
) -> Option<ClassDecl> {
    // `package` mirrors the compilation unit package; resolver fields are
    // copied onto the resulting class for codegen-time name resolution.
    let declared_flags = parse_modifiers(node);
    let mut flags = declared_flags;
    let name = node
        .child_token(SyntaxKind::Ident)
        .map(|token| token.text().to_string())?;
    let prefix = if package.is_empty() {
        String::new()
    } else {
        format!("{}/", package.replace('.', "/"))
    };
    let is_local = outer.is_some_and(|parent| parent.local);
    let internal_name = outer.map_or_else(
        || format!("{prefix}{name}"),
        |parent| {
            if parent.local {
                format!("{}${}{}", parent.internal, parent.local_index, name)
            } else {
                format!("{}${name}", parent.internal)
            }
        },
    );
    let static_nested = outer.is_some()
        && !is_local
        && (declared_flags & ACC_STATIC != 0
            || outer.is_some_and(|parent| parent.parent_is_interface));
    let (outer_class, outer_field, inner_name, inner_flags) = if let Some(parent) = outer {
        let needs_outer_instance = if parent.local {
            !parent.enclosing_static
        } else {
            !static_nested && !parent.parent_is_interface
        };
        let mut inner_flags = if parent.local {
            declared_flags & (ACC_FINAL | ACC_ABSTRACT)
        } else {
            let mut values = declared_flags;
            if parent.parent_is_interface {
                values |= ACC_PUBLIC | ACC_STATIC;
            } else if static_nested {
                values |= ACC_STATIC;
            }
            values
        };
        if parent.parent_is_interface && !parent.local {
            inner_flags |= ACC_PUBLIC | ACC_STATIC;
        }
        (
            Some(parent.internal.clone()),
            if needs_outer_instance {
                Some("this$0".to_string())
            } else {
                None
            },
            Some(name.clone()),
            inner_flags,
        )
    } else {
        (None, None, None, 0)
    };
    let enclosing_method = if let Some(parent) = outer {
        if parent.local {
            parent
                .enclosing_method
                .as_ref()
                .map(|(method, desc)| (parent.internal.clone(), method.clone(), desc.clone()))
        } else {
            None
        }
    } else {
        None
    };
    if let Some(parent) = outer {
        flags &= !(ACC_STATIC | ACC_PRIVATE | ACC_PROTECTED);
        if declared_flags & ACC_PROTECTED != 0 || parent.parent_is_interface {
            flags |= ACC_PUBLIC;
        }
        if parent.local {
            flags &= !ACC_PUBLIC;
        }
    }
    let nest_host = outer.map(|parent| parent.nest_root.clone());
    let previous_class = ctx.current_class.clone();
    let previous_nest = ctx.current_nest_root.clone();
    let previous_method = ctx.current_method.clone();
    ctx.current_class = internal_name.clone();
    ctx.current_nest_root =
        outer.map_or_else(|| internal_name.clone(), |parent| parent.nest_root.clone());
    ctx.current_method = None;
    let saved_names = ctx.type_var_names.clone();
    let saved_erasures = ctx.type_var_erasures.clone();
    let type_params_sig = enter_type_params(node, ctx);
    let super_node = node
        .child_node(SyntaxKind::ExtendsClause)
        .and_then(|clause| clause.child_node(SyntaxKind::TypeRef));
    let super_name = super_node.as_ref().map_or_else(
        || "java/lang/Object".to_string(),
        |ty| match type_from_ref(ty, ctx) {
            JType::Object(name) => name,
            _ => "java/lang/Object".to_string(),
        },
    );
    let mut interfaces = Vec::new();
    let mut interface_nodes = Vec::new();
    if let Some(clause) = node.child_node(SyntaxKind::ImplementsClause) {
        if let Some(list) = clause.child_node(SyntaxKind::TypeList) {
            for ty in list.children_nodes(SyntaxKind::TypeRef) {
                if let JType::Object(name) = type_from_ref(&ty, ctx) {
                    interfaces.push(name);
                }
                interface_nodes.push(ty);
            }
        }
    }
    let mut class_signature = None;
    let super_generic = super_node
        .as_ref()
        .is_some_and(|ty| type_ref_has_generics(ty, ctx));
    let interfaces_generic = interface_nodes
        .iter()
        .any(|ty| type_ref_has_generics(ty, ctx));
    if type_params_sig.is_some() || super_generic || interfaces_generic {
        let mut sig = type_params_sig.clone().unwrap_or_default();
        sig.push_str(&super_node.as_ref().map_or_else(
            || "Ljava/lang/Object;".to_string(),
            |ty| type_signature(ty, ctx),
        ));
        for ty in &interface_nodes {
            sig.push_str(&type_signature(ty, ctx));
        }
        class_signature = Some(sig);
    }
    flags |= ACC_SUPER;
    let line = node.child_token(SyntaxKind::KwClass).map_or_else(
        || ctx.lines.line(node.range().start()),
        |token| ctx.lines.line(token.range().start()),
    );
    let (annotations, invisible_annotations, mut deprecated) = extract_annotations(node, ctx);
    deprecated |= has_deprecated_doc_comment(ctx.source, node.range().start());
    let mut fields = Vec::new();
    let mut methods = Vec::new();
    let mut static_init = Vec::new();
    let mut instance_init = Vec::new();
    let mut has_explicit_constructor = false;
    let body = node.child_node(SyntaxKind::ClassBody)?;
    for member in body.children_nodes(SyntaxKind::Member) {
        let Some(member_node) = member.first_child_node() else {
            continue;
        };
        match member_node.kind() {
            SyntaxKind::FieldDecl => {
                extract_field(
                    member_node,
                    &mut fields,
                    &mut static_init,
                    &mut instance_init,
                    ctx,
                    false,
                );
            }
            SyntaxKind::MethodDecl => {
                if let Some(method) = extract_method(member_node, ctx) {
                    methods.push(method);
                }
            }
            SyntaxKind::ConstructorDecl => {
                has_explicit_constructor = true;
                if let Some(method) = extract_constructor(member_node, ctx) {
                    methods.push(method);
                }
            }
            SyntaxKind::InitializerBlock => {
                let is_static = member_node.child_token(SyntaxKind::KwStatic).is_some();
                if let Some(block_node) = member_node.child_node(SyntaxKind::Block) {
                    if let Some(block) = extract_block(&block_node, ctx) {
                        if is_static {
                            static_init.push(InitItem::Block(block));
                        } else {
                            instance_init.push(InitItem::Block(block));
                        }
                    }
                }
            }
            SyntaxKind::TypeDecl => {
                if let Some(nested_node) = member_node.first_child_node() {
                    let child_outer = NestedOuter {
                        internal: internal_name.clone(),
                        nest_root: outer.map_or_else(
                            || internal_name.clone(),
                            |parent| parent.nest_root.clone(),
                        ),
                        parent_is_interface: flags & (ACC_INTERFACE | ACC_ANNOTATION) != 0,
                        local: false,
                        local_index: 0,
                        enclosing_method: None,
                        enclosing_static: false,
                    };
                    match nested_node.kind() {
                        SyntaxKind::ClassDecl => {
                            if let Some(child) = extract_class(
                                nested_node,
                                package,
                                source_file,
                                Some(&child_outer),
                                ctx,
                                nested_classes,
                            ) {
                                nested_classes.push(child);
                            }
                        }
                        SyntaxKind::InterfaceDecl | SyntaxKind::AnnotationTypeDecl => {
                            if let Some(child) = extract_interface(
                                nested_node,
                                package,
                                source_file,
                                nested_node.kind() == SyntaxKind::AnnotationTypeDecl,
                                Some(&child_outer),
                                ctx,
                                nested_classes,
                            ) {
                                nested_classes.push(child);
                            }
                        }
                        SyntaxKind::EnumDecl => {
                            if let Some(child) = extract_enum(
                                nested_node,
                                package,
                                source_file,
                                Some(&child_outer),
                                ctx,
                                nested_classes,
                            ) {
                                nested_classes.push(child);
                            }
                        }
                        _ => ctx.error(member_node, "unsupported nested type declaration"),
                    }
                }
            }
            SyntaxKind::EmptyDecl => {}
            _ => {}
        }
    }
    if !has_explicit_constructor {
        let visibility = if outer.is_some() {
            inner_flags & (ACC_PUBLIC | ACC_PRIVATE | ACC_PROTECTED)
        } else {
            flags & (ACC_PUBLIC | ACC_PRIVATE | ACC_PROTECTED)
        };
        methods.insert(
            0,
            MethodDecl {
                name: "<init>".into(),
                flags: visibility,
                return_ty: JType::Void,
                params: Vec::new(),
                body: Some(Block {
                    statements: Vec::new(),
                    closing_line: line,
                }),
                line,
                closing_line: line,
                is_constructor: true,
                synthetic_default: true,
                descriptor: "()V".into(),
                signature: None,
                throws: Vec::new(),
                annotations: Vec::new(),
                invisible_annotations: Vec::new(),
                deprecated: false,
                annotation_default: None,
                enum_synthetic: 0,
                bridge: None,
            },
        );
    }
    let has_assertions = methods
        .iter()
        .filter_map(|method| method.body.as_ref())
        .any(block_has_assert)
        || static_init.iter().any(|item| match item {
            InitItem::Block(block) => block_has_assert(block),
            InitItem::Field { expr, .. } => expr_has_assert(expr),
        })
        || instance_init.iter().any(|item| match item {
            InitItem::Block(block) => block_has_assert(block),
            InitItem::Field { expr, .. } => expr_has_assert(expr),
        });
    if has_assertions {
        fields.push(FieldDecl {
            name: "$assertionsDisabled".into(),
            ty: JType::Boolean,
            flags: ACC_STATIC | ACC_FINAL | ACC_SYNTHETIC,
            constant: None,
            signature: None,
            annotations: Vec::new(),
            invisible_annotations: Vec::new(),
            deprecated: false,
        });
    }
    if let Some(outer_internal) = &outer_class {
        if outer_field.is_some() {
            let outer_ty = JType::Object(outer_internal.clone());
            for method in methods.iter_mut().filter(|method| method.is_constructor) {
                let outer_param_flags = if inner_flags & ACC_PRIVATE != 0 {
                    0x1010
                } else {
                    0x8010
                };
                method.params.insert(
                    0,
                    Param {
                        name: String::new(),
                        ty: outer_ty.clone(),
                        synthetic: true,
                        synthetic_flags: outer_param_flags,
                        param_flags: 0,
                    },
                );
                method.descriptor = make_descriptor(&method.params, &JType::Void);
            }
            fields.push(FieldDecl {
                name: "this$0".into(),
                ty: outer_ty,
                flags: ACC_FINAL | ACC_SYNTHETIC,
                constant: None,
                signature: None,
                annotations: Vec::new(),
                invisible_annotations: Vec::new(),
                deprecated: false,
            });
        }
    }
    let result = Some(ClassDecl {
        name,
        internal_name,
        flags,
        super_name,
        interfaces,
        fields,
        methods,
        static_init,
        instance_init,
        line,
        source_file: source_file.to_string(),
        package: ctx.resolver.package.clone(),
        imports: ctx.resolver.imports.clone(),
        wildcard_imports: ctx.resolver.wildcard_imports.clone(),
        declared: ctx.resolver.declared.clone(),
        static_imports: ctx.resolver.static_imports.clone(),
        static_wildcard_imports: ctx.resolver.static_wildcard_imports.clone(),
        signature: class_signature,
        annotations,
        invisible_annotations,
        deprecated,
        outer: outer_class,
        needs_outer_field: outer_field.is_some(),
        outer_field,
        inner_name,
        inner_flags,
        nest_host,
        nest_members: Vec::new(),
        enum_constants: Vec::new(),
        has_assertions,
        is_local,
        enclosing_method,
    });
    ctx.type_var_names = saved_names;
    ctx.type_var_erasures = saved_erasures;
    ctx.current_class = previous_class;
    ctx.current_nest_root = previous_nest;
    ctx.current_method = previous_method;
    result
}

fn extract_enum(
    node: &SyntaxNode,
    package: &str,
    source_file: &str,
    outer: Option<&NestedOuter>,
    ctx: &mut ExtractContext<'_>,
    nested_classes: &mut Vec<ClassDecl>,
) -> Option<ClassDecl> {
    let declared_flags = parse_modifiers(node);
    let mut flags = declared_flags | ACC_ENUM | ACC_SUPER | ACC_FINAL;
    let name = node
        .child_token(SyntaxKind::Ident)
        .map(|token| token.text().to_string())?;
    let prefix = if package.is_empty() {
        String::new()
    } else {
        format!("{}/", package.replace('.', "/"))
    };
    let internal_name = outer.map_or_else(
        || format!("{prefix}{name}"),
        |parent| format!("{}${name}", parent.internal),
    );
    let (outer_class, inner_name, inner_flags) = if let Some(parent) = outer {
        let mut inner_flags = declared_flags | ACC_STATIC | ACC_FINAL | ACC_ENUM;
        if parent.parent_is_interface {
            inner_flags |= ACC_PUBLIC;
        }
        let mut class_flags = flags & !(ACC_STATIC | ACC_PRIVATE | ACC_PROTECTED);
        if declared_flags & ACC_PROTECTED != 0 || parent.parent_is_interface {
            class_flags |= ACC_PUBLIC;
        }
        flags = class_flags;
        (
            Some(parent.internal.clone()),
            Some(name.clone()),
            inner_flags,
        )
    } else {
        (None, None, 0)
    };
    let nest_host = outer.map(|parent| parent.nest_root.clone());
    let mut interfaces = Vec::new();
    let mut interface_nodes = Vec::new();
    if let Some(clause) = node.child_node(SyntaxKind::ImplementsClause)
        && let Some(list) = clause.child_node(SyntaxKind::TypeList)
    {
        for ty in list.children_nodes(SyntaxKind::TypeRef) {
            if let JType::Object(name) = type_from_ref(&ty, ctx) {
                interfaces.push(name);
            }
            interface_nodes.push(ty);
        }
    }
    let line = node.child_token(SyntaxKind::KwEnum).map_or_else(
        || ctx.lines.line(node.range().start()),
        |token| ctx.lines.line(token.range().start()),
    );
    let (annotations, invisible_annotations, deprecated) = extract_annotations(node, ctx);
    let mut class_signature = format!("Ljava/lang/Enum<L{internal_name};>;");
    for ty in &interface_nodes {
        class_signature.push_str(&type_signature(ty, ctx));
    }
    let enum_type = JType::Object(internal_name.clone());
    let enum_array = JType::Array(Box::new(enum_type.clone()));
    let mut fields = Vec::new();
    let mut methods = Vec::new();
    let mut static_init = Vec::new();
    let mut instance_init = Vec::new();
    let mut enum_constants = Vec::new();
    let body = node.child_node(SyntaxKind::EnumBody)?;
    if let Some(list) = body.child_node(SyntaxKind::EnumConstantList) {
        for constant in list.children_nodes(SyntaxKind::EnumConstant) {
            let Some(const_name) = constant.child_token(SyntaxKind::Ident) else {
                continue;
            };
            if constant.child_node(SyntaxKind::ClassBody).is_some() {
                ctx.error(&constant, "enum constant class bodies are not supported");
                continue;
            }
            let const_line = ctx.lines.line(constant.range().start());
            let mut args = Vec::new();
            if let Some(arg_list) = constant.child_node(SyntaxKind::ArgList) {
                for arg in arg_list.children_nodes(SyntaxKind::Expr) {
                    if let Some(expr) = extract_expr(&arg, ctx) {
                        args.push(expr);
                    }
                }
            }
            let const_text = const_name.text().to_string();
            enum_constants.push(EnumConstantInfo {
                name: const_text.clone(),
                line: const_line,
                args,
            });
            fields.push(FieldDecl {
                name: const_text,
                ty: enum_type.clone(),
                flags: ACC_PUBLIC | ACC_STATIC | ACC_FINAL | ACC_ENUM,
                constant: None,
                signature: None,
                annotations: Vec::new(),
                invisible_annotations: Vec::new(),
                deprecated: false,
            });
        }
    }
    let mut has_explicit_constructor = false;
    for member in body.children_nodes(SyntaxKind::Member) {
        let Some(member_node) = member.first_child_node() else {
            continue;
        };
        match member_node.kind() {
            SyntaxKind::FieldDecl => {
                extract_field(
                    member_node,
                    &mut fields,
                    &mut static_init,
                    &mut instance_init,
                    ctx,
                    false,
                );
            }
            SyntaxKind::MethodDecl => {
                if let Some(method) = extract_method(member_node, ctx) {
                    methods.push(method);
                }
            }
            SyntaxKind::ConstructorDecl => {
                has_explicit_constructor = true;
                if let Some(mut method) = extract_constructor(member_node, ctx) {
                    method.flags = (method.flags | ACC_PRIVATE) & !(ACC_PUBLIC | ACC_PROTECTED);
                    methods.push(method);
                }
            }
            SyntaxKind::InitializerBlock => {
                let is_static = member_node.child_token(SyntaxKind::KwStatic).is_some();
                if let Some(block_node) = member_node.child_node(SyntaxKind::Block)
                    && let Some(block) = extract_block(&block_node, ctx)
                {
                    if is_static {
                        static_init.push(InitItem::Block(block));
                    } else {
                        instance_init.push(InitItem::Block(block));
                    }
                }
            }
            SyntaxKind::TypeDecl => {
                if let Some(nested_node) = member_node.first_child_node() {
                    let child_outer = NestedOuter {
                        internal: internal_name.clone(),
                        nest_root: outer.map_or_else(
                            || internal_name.clone(),
                            |parent| parent.nest_root.clone(),
                        ),
                        parent_is_interface: false,
                        local: false,
                        local_index: 0,
                        enclosing_method: None,
                        enclosing_static: false,
                    };
                    match nested_node.kind() {
                        SyntaxKind::ClassDecl => {
                            if let Some(child) = extract_class(
                                nested_node,
                                package,
                                source_file,
                                Some(&child_outer),
                                ctx,
                                nested_classes,
                            ) {
                                nested_classes.push(child);
                            }
                        }
                        SyntaxKind::InterfaceDecl | SyntaxKind::AnnotationTypeDecl => {
                            if let Some(child) = extract_interface(
                                nested_node,
                                package,
                                source_file,
                                nested_node.kind() == SyntaxKind::AnnotationTypeDecl,
                                Some(&child_outer),
                                ctx,
                                nested_classes,
                            ) {
                                nested_classes.push(child);
                            }
                        }
                        SyntaxKind::EnumDecl => {
                            if let Some(child) = extract_enum(
                                nested_node,
                                package,
                                source_file,
                                Some(&child_outer),
                                ctx,
                                nested_classes,
                            ) {
                                nested_classes.push(child);
                            }
                        }
                        _ => ctx.error(member_node, "unsupported nested type declaration"),
                    }
                }
            }
            SyntaxKind::EmptyDecl => {}
            _ => {}
        }
    }
    let synth_param = |ty: JType, flags: u16| Param {
        name: String::new(),
        ty,
        synthetic: true,
        synthetic_flags: flags,
        param_flags: 0,
    };
    let string_ty = JType::Object("java/lang/String".into());
    for method in methods.iter_mut().filter(|method| method.is_constructor) {
        if method.signature.is_none() {
            method.signature = Some(method.descriptor.clone());
        }
        method.params.insert(0, synth_param(JType::Int, 0x1000));
        method
            .params
            .insert(0, synth_param(string_ty.clone(), 0x1000));
        method.descriptor = make_descriptor(&method.params, &JType::Void);
    }
    if !has_explicit_constructor {
        let params = vec![
            synth_param(string_ty.clone(), 0x1000),
            synth_param(JType::Int, 0x1000),
        ];
        let descriptor = make_descriptor(&params, &JType::Void);
        methods.insert(
            0,
            MethodDecl {
                name: "<init>".into(),
                flags: ACC_PRIVATE,
                return_ty: JType::Void,
                params,
                body: Some(Block {
                    statements: Vec::new(),
                    closing_line: line,
                }),
                line,
                closing_line: line,
                is_constructor: true,
                synthetic_default: true,
                descriptor,
                signature: Some("()V".into()),
                throws: Vec::new(),
                annotations: Vec::new(),
                invisible_annotations: Vec::new(),
                deprecated: false,
                annotation_default: None,
                enum_synthetic: 0,
                bridge: None,
            },
        );
    }
    let values_descriptor = format!("(){}", enum_array.descriptor());
    let valueof_descriptor = format!("(Ljava/lang/String;){}", enum_type.descriptor());
    let synthetic_method = |method_name: &str,
                            method_flags: u16,
                            return_ty: JType,
                            params: Vec<Param>,
                            descriptor: String,
                            kind: u8| MethodDecl {
        name: method_name.into(),
        flags: method_flags,
        return_ty,
        params,
        body: None,
        line,
        closing_line: line,
        is_constructor: false,
        synthetic_default: false,
        descriptor,
        signature: None,
        throws: Vec::new(),
        annotations: Vec::new(),
        invisible_annotations: Vec::new(),
        deprecated: false,
        annotation_default: None,
        enum_synthetic: kind,
        bridge: None,
    };
    let mut all_methods = Vec::new();
    all_methods.push(synthetic_method(
        "values",
        ACC_PUBLIC | ACC_STATIC,
        enum_array.clone(),
        Vec::new(),
        values_descriptor.clone(),
        1,
    ));
    all_methods.push(synthetic_method(
        "valueOf",
        ACC_PUBLIC | ACC_STATIC,
        enum_type.clone(),
        vec![Param {
            name: String::new(),
            ty: string_ty.clone(),
            synthetic: true,
            synthetic_flags: 0x8000,
            param_flags: 0,
        }],
        valueof_descriptor,
        2,
    ));
    all_methods.extend(methods);
    all_methods.push(synthetic_method(
        "$values",
        ACC_PRIVATE | ACC_STATIC | ACC_SYNTHETIC,
        enum_array.clone(),
        Vec::new(),
        values_descriptor,
        3,
    ));
    fields.push(FieldDecl {
        name: "$VALUES".into(),
        ty: enum_array,
        flags: ACC_PRIVATE | ACC_STATIC | ACC_FINAL | ACC_SYNTHETIC,
        constant: None,
        signature: None,
        annotations: Vec::new(),
        invisible_annotations: Vec::new(),
        deprecated: false,
    });
    Some(ClassDecl {
        name,
        internal_name,
        flags,
        super_name: "java/lang/Enum".into(),
        interfaces,
        fields,
        methods: all_methods,
        static_init,
        instance_init,
        line,
        source_file: source_file.to_string(),
        package: ctx.resolver.package.clone(),
        imports: ctx.resolver.imports.clone(),
        wildcard_imports: ctx.resolver.wildcard_imports.clone(),
        declared: ctx.resolver.declared.clone(),
        static_imports: ctx.resolver.static_imports.clone(),
        static_wildcard_imports: ctx.resolver.static_wildcard_imports.clone(),
        signature: Some(class_signature),
        annotations,
        invisible_annotations,
        deprecated,
        outer: outer_class,
        outer_field: None,
        needs_outer_field: false,
        inner_name,
        inner_flags,
        nest_host,
        nest_members: Vec::new(),
        enum_constants,
        has_assertions: false,
        is_local: outer.is_some_and(|parent| parent.local),
        enclosing_method: outer.and_then(|parent| {
            if parent.local {
                parent
                    .enclosing_method
                    .as_ref()
                    .map(|(method, desc)| (parent.internal.clone(), method.clone(), desc.clone()))
            } else {
                None
            }
        }),
    })
}

fn extract_interface(
    node: &SyntaxNode,
    package: &str,
    source_file: &str,
    is_annotation: bool,
    outer: Option<&NestedOuter>,
    ctx: &mut ExtractContext<'_>,
    nested_classes: &mut Vec<ClassDecl>,
) -> Option<ClassDecl> {
    let declared_flags = parse_modifiers(node);
    let mut flags = declared_flags | ACC_INTERFACE | ACC_ABSTRACT;
    if is_annotation {
        flags |= ACC_ANNOTATION;
    }
    let name = node
        .child_token(SyntaxKind::Ident)
        .map(|token| token.text().to_string())?;
    let prefix = if package.is_empty() {
        String::new()
    } else {
        format!("{}/", package.replace('.', "/"))
    };
    let internal_name = outer.map_or_else(
        || format!("{prefix}{name}"),
        |parent| format!("{}${name}", parent.internal),
    );
    let (outer_class, inner_name, inner_flags) = if let Some(parent) = outer {
        let mut inner_flags = declared_flags | ACC_STATIC | ACC_INTERFACE | ACC_ABSTRACT;
        if is_annotation {
            inner_flags |= ACC_ANNOTATION;
        }
        if parent.parent_is_interface {
            inner_flags |= ACC_PUBLIC;
        }
        let mut class_flags = flags & !(ACC_STATIC | ACC_PRIVATE | ACC_PROTECTED);
        if declared_flags & ACC_PROTECTED != 0 || parent.parent_is_interface {
            class_flags |= ACC_PUBLIC;
        }
        flags = class_flags;
        (
            Some(parent.internal.clone()),
            Some(name.clone()),
            inner_flags,
        )
    } else {
        (None, None, 0)
    };
    let nest_host = outer.map(|parent| parent.nest_root.clone());
    let saved_names = ctx.type_var_names.clone();
    let saved_erasures = ctx.type_var_erasures.clone();
    let type_params_sig = enter_type_params(node, ctx);
    let mut interfaces = Vec::new();
    let mut interface_nodes = Vec::new();
    if let Some(clause) = node.child_node(SyntaxKind::ExtendsClause) {
        for ty in clause.children_nodes(SyntaxKind::TypeRef) {
            if let JType::Object(name) = type_from_ref(&ty, ctx) {
                interfaces.push(name);
            }
            interface_nodes.push(ty);
        }
    }
    if is_annotation {
        interfaces.push("java/lang/annotation/Annotation".into());
    }
    let (annotations, invisible_annotations, mut deprecated) = extract_annotations(node, ctx);
    deprecated |= has_deprecated_doc_comment(ctx.source, node.range().start());
    let mut class_signature = None;
    if type_params_sig.is_some()
        || interface_nodes
            .iter()
            .any(|ty| type_ref_has_generics(ty, ctx))
    {
        let mut sig = type_params_sig.clone().unwrap_or_default();
        sig.push_str("Ljava/lang/Object;");
        for ty in &interface_nodes {
            sig.push_str(&type_signature(ty, ctx));
        }
        class_signature = Some(sig);
    }
    let line = ctx.lines.line(node.range().start());
    let mut fields = Vec::new();
    let mut methods = Vec::new();
    let mut static_init = Vec::new();
    let mut instance_init = Vec::new();
    let body = node.child_node(SyntaxKind::ClassBody)?;
    for member in body.children_nodes(SyntaxKind::Member) {
        let Some(member_node) = member.first_child_node() else {
            continue;
        };
        match member_node.kind() {
            SyntaxKind::FieldDecl => {
                extract_field(
                    member_node,
                    &mut fields,
                    &mut static_init,
                    &mut instance_init,
                    ctx,
                    true,
                );
            }
            SyntaxKind::MethodDecl => {
                if let Some(mut method) = extract_method(member_node, ctx) {
                    if method.body.is_some() {
                        if method.flags & ACC_PRIVATE == 0 {
                            method.flags |= ACC_PUBLIC;
                        }
                        method.flags &= !ACC_ABSTRACT;
                    } else {
                        method.flags |= ACC_PUBLIC | ACC_ABSTRACT;
                    }
                    methods.push(method);
                }
            }
            SyntaxKind::InitializerBlock => {}
            SyntaxKind::TypeDecl => {
                if let Some(nested_node) = member_node.first_child_node() {
                    let child_outer = NestedOuter {
                        internal: internal_name.clone(),
                        nest_root: outer.map_or_else(
                            || internal_name.clone(),
                            |parent| parent.nest_root.clone(),
                        ),
                        parent_is_interface: true,
                        local: false,
                        local_index: 0,
                        enclosing_method: None,
                        enclosing_static: false,
                    };
                    match nested_node.kind() {
                        SyntaxKind::ClassDecl => {
                            if let Some(child) = extract_class(
                                nested_node,
                                package,
                                source_file,
                                Some(&child_outer),
                                ctx,
                                nested_classes,
                            ) {
                                nested_classes.push(child);
                            }
                        }
                        SyntaxKind::InterfaceDecl | SyntaxKind::AnnotationTypeDecl => {
                            if let Some(child) = extract_interface(
                                nested_node,
                                package,
                                source_file,
                                nested_node.kind() == SyntaxKind::AnnotationTypeDecl,
                                Some(&child_outer),
                                ctx,
                                nested_classes,
                            ) {
                                nested_classes.push(child);
                            }
                        }
                        SyntaxKind::EnumDecl => {
                            if let Some(child) = extract_enum(
                                nested_node,
                                package,
                                source_file,
                                Some(&child_outer),
                                ctx,
                                nested_classes,
                            ) {
                                nested_classes.push(child);
                            }
                        }
                        _ => ctx.error(member_node, "unsupported nested type declaration"),
                    }
                }
            }
            SyntaxKind::EmptyDecl => {}
            _ => {}
        }
    }
    let result = Some(ClassDecl {
        name,
        internal_name,
        flags,
        super_name: "java/lang/Object".into(),
        interfaces,
        fields,
        methods,
        static_init,
        instance_init,
        line,
        source_file: source_file.to_string(),
        package: ctx.resolver.package.clone(),
        imports: ctx.resolver.imports.clone(),
        wildcard_imports: ctx.resolver.wildcard_imports.clone(),
        declared: ctx.resolver.declared.clone(),
        static_imports: ctx.resolver.static_imports.clone(),
        static_wildcard_imports: ctx.resolver.static_wildcard_imports.clone(),
        signature: class_signature,
        annotations,
        invisible_annotations,
        deprecated,
        outer: outer_class,
        outer_field: None,
        needs_outer_field: false,
        inner_name,
        inner_flags,
        nest_host,
        nest_members: Vec::new(),
        enum_constants: Vec::new(),
        has_assertions: false,
        is_local: outer.is_some_and(|parent| parent.local),
        enclosing_method: outer.and_then(|parent| {
            if parent.local {
                parent
                    .enclosing_method
                    .as_ref()
                    .map(|(method, desc)| (parent.internal.clone(), method.clone(), desc.clone()))
            } else {
                None
            }
        }),
    });
    ctx.type_var_names = saved_names;
    ctx.type_var_erasures = saved_erasures;
    result
}

fn extract_field(
    node: &SyntaxNode,
    fields: &mut Vec<FieldDecl>,
    static_init: &mut Vec<InitItem>,
    instance_init: &mut Vec<InitItem>,
    ctx: &mut ExtractContext<'_>,
    interface_member: bool,
) {
    let mut flags = parse_modifiers(node);
    if interface_member {
        flags |= ACC_PUBLIC | ACC_STATIC | ACC_FINAL;
    }
    let (annotations, invisible_annotations, mut deprecated) = extract_annotations(node, ctx);
    deprecated |= has_deprecated_doc_comment(ctx.source, node.range().start());
    let ty_node = node.child_node(SyntaxKind::TypeRef);
    let ty = ty_node
        .as_ref()
        .map_or(JType::Object("java/lang/Object".into()), |ty| {
            type_from_ref(ty, ctx)
        });
    let base_signature = ty_node.as_ref().map(|ty| type_signature(ty, ctx));
    let Some(decls) = node.child_node(SyntaxKind::VarDeclList) else {
        return;
    };
    for declarator in decls.children_nodes(SyntaxKind::VarDeclarator) {
        let Some(name_token) = declarator.child_token(SyntaxKind::Ident) else {
            continue;
        };
        let name = name_token.text().to_string();
        let dims = trailing_array_dims(&declarator);
        let field_ty = wrap_array(ty.clone(), dims);
        let field_signature = base_signature.as_ref().and_then(|base| {
            let mut full = String::new();
            for _ in 0..dims {
                full.push('[');
            }
            full.push_str(base);
            (full != field_ty.descriptor()).then_some(full)
        });
        let line = ctx.lines.line(declarator.range().start());
        let init = declarator
            .child_node(SyntaxKind::Expr)
            .and_then(|expr| extract_expr(&expr, ctx));
        let is_final = flags & ACC_FINAL != 0;
        let mut constant = None;
        if is_final {
            if let Some(expr) = &init {
                constant = constant_value(expr, &field_ty);
            }
        }
        fields.push(FieldDecl {
            name,
            ty: field_ty.clone(),
            flags,
            constant,
            signature: field_signature,
            annotations: annotations.clone(),
            invisible_annotations: invisible_annotations.clone(),
            deprecated,
        });
        if let Some(expr) = init {
            let is_constant = flags & ACC_STATIC != 0
                && fields.last().is_some_and(|field| field.constant.is_some());
            if !is_constant {
                let item = InitItem::Field {
                    name: fields
                        .last()
                        .map_or_else(String::new, |field| field.name.clone()),
                    ty: field_ty.clone(),
                    expr,
                    line,
                };
                if flags & ACC_STATIC != 0 {
                    static_init.push(item);
                } else {
                    instance_init.push(item);
                }
            }
        }
    }
}

fn has_varargs(node: &SyntaxNode) -> bool {
    node.child_node(SyntaxKind::ParamList).is_some_and(|list| {
        list.children_nodes(SyntaxKind::Param)
            .last()
            .is_some_and(|param| param.child_token(SyntaxKind::Ellipsis).is_some())
    })
}

fn extract_method(node: &SyntaxNode, ctx: &mut ExtractContext<'_>) -> Option<MethodDecl> {
    let saved_names = ctx.type_var_names.clone();
    let saved_erasures = ctx.type_var_erasures.clone();
    let mut flags = parse_modifiers(node);
    if has_varargs(node) {
        flags |= ACC_VARARGS;
    }
    let name = node
        .child_token(SyntaxKind::Ident)
        .map(|token| token.text().to_string())?;
    let type_params_sig = enter_type_params(node, ctx);
    let return_ty = node
        .child_node(SyntaxKind::TypeRef)
        .map_or(JType::Void, |ty| type_from_ref(&ty, ctx));
    let params = extract_params(node, ctx);
    let descriptor = make_descriptor(&params, &return_ty);
    let (throws, throws_signatures) = extract_throws(node, ctx);
    let generic_throws =
        node.child_node(SyntaxKind::ThrowsClause)
            .map_or_else(Vec::new, |clause| {
                clause.child_node(SyntaxKind::TypeList).map_or_else(
                    || clause.children_nodes(SyntaxKind::TypeRef),
                    |list| list.children_nodes(SyntaxKind::TypeRef),
                )
            });
    let throws_generic = generic_throws
        .iter()
        .any(|ty| type_ref_has_generics(ty, ctx));
    let generic_throws_signatures: Vec<String> = throws_signatures
        .iter()
        .zip(&generic_throws)
        .filter(|(_, ty)| type_ref_has_generics(ty, ctx))
        .map(|(sig, _)| sig.clone())
        .collect();
    let signature = method_signature(
        node,
        ctx,
        type_params_sig.as_deref(),
        &return_ty,
        &descriptor,
        &generic_throws_signatures,
        throws_generic,
    );
    let body_node = node.child_node(SyntaxKind::Block);
    let previous_method = ctx.current_method.clone();
    ctx.current_method = Some((name.clone(), descriptor.clone(), flags & ACC_STATIC != 0));
    let body = body_node
        .as_ref()
        .and_then(|block| extract_block(block, ctx));
    ctx.current_method = previous_method;
    let line = ctx.lines.line(node.range().start());
    let closing_line = body_node.as_ref().map_or(line, |block| {
        block
            .child_token(SyntaxKind::RBrace)
            .map_or(line, |token| ctx.lines.line(token.range().start()))
    });
    let (annotations, invisible_annotations, mut deprecated) = extract_annotations(node, ctx);
    deprecated |= has_deprecated_doc_comment(ctx.source, node.range().start());
    let annotation_default = extract_annotation_default(node, ctx);
    let result = Some(MethodDecl {
        name,
        flags,
        return_ty,
        params,
        body,
        line,
        closing_line,
        is_constructor: false,
        synthetic_default: false,
        descriptor,
        signature,
        throws,
        annotations,
        invisible_annotations,
        deprecated,
        annotation_default,
        enum_synthetic: 0,
        bridge: None,
    });
    ctx.type_var_names = saved_names;
    ctx.type_var_erasures = saved_erasures;
    result
}

fn extract_constructor(node: &SyntaxNode, ctx: &mut ExtractContext<'_>) -> Option<MethodDecl> {
    let saved_names = ctx.type_var_names.clone();
    let saved_erasures = ctx.type_var_erasures.clone();
    let mut flags = parse_modifiers(node);
    if has_varargs(node) {
        flags |= ACC_VARARGS;
    }
    let type_params_sig = enter_type_params(node, ctx);
    let params = extract_params(node, ctx);
    let descriptor = make_descriptor(&params, &JType::Void);
    let (throws, throws_signatures) = extract_throws(node, ctx);
    let generic_throws =
        node.child_node(SyntaxKind::ThrowsClause)
            .map_or_else(Vec::new, |clause| {
                clause.child_node(SyntaxKind::TypeList).map_or_else(
                    || clause.children_nodes(SyntaxKind::TypeRef),
                    |list| list.children_nodes(SyntaxKind::TypeRef),
                )
            });
    let throws_generic = generic_throws
        .iter()
        .any(|ty| type_ref_has_generics(ty, ctx));
    let generic_throws_signatures: Vec<String> = throws_signatures
        .iter()
        .zip(&generic_throws)
        .filter(|(_, ty)| type_ref_has_generics(ty, ctx))
        .map(|(sig, _)| sig.clone())
        .collect();
    let signature = method_signature(
        node,
        ctx,
        type_params_sig.as_deref(),
        &JType::Void,
        &descriptor,
        &generic_throws_signatures,
        throws_generic,
    );
    let body_node = node.child_node(SyntaxKind::Block);
    let previous_method = ctx.current_method.clone();
    ctx.current_method = Some(("<init>".into(), descriptor.clone(), false));
    let body = body_node
        .as_ref()
        .and_then(|block| extract_block(block, ctx));
    ctx.current_method = previous_method;
    let line = ctx.lines.line(node.range().start());
    let closing_line = body_node.as_ref().map_or(line, |block| {
        block
            .child_token(SyntaxKind::RBrace)
            .map_or(line, |token| ctx.lines.line(token.range().start()))
    });
    let (annotations, invisible_annotations, mut deprecated) = extract_annotations(node, ctx);
    deprecated |= has_deprecated_doc_comment(ctx.source, node.range().start());
    let result = Some(MethodDecl {
        name: "<init>".into(),
        flags,
        return_ty: JType::Void,
        params,
        body,
        line,
        closing_line,
        is_constructor: true,
        synthetic_default: false,
        descriptor,
        signature,
        throws,
        annotations,
        invisible_annotations,
        deprecated,
        annotation_default: None,
        enum_synthetic: 0,
        bridge: None,
    });
    ctx.type_var_names = saved_names;
    ctx.type_var_erasures = saved_erasures;
    result
}

fn extract_params(node: &SyntaxNode, ctx: &mut ExtractContext<'_>) -> Vec<Param> {
    let mut params = Vec::new();
    let Some(list) = node.child_node(SyntaxKind::ParamList) else {
        return params;
    };
    for param in list.children_nodes(SyntaxKind::Param) {
        let Some(name_token) = param.child_token(SyntaxKind::Ident) else {
            // Receiver parameter (`Type this`): not part of the descriptor.
            continue;
        };
        let name = name_token.text().to_string();
        let mut ty = param
            .child_node(SyntaxKind::TypeRef)
            .map_or(JType::Object("java/lang/Object".into()), |ty| {
                type_from_ref(&ty, ctx)
            });
        ty = wrap_array(ty, trailing_array_dims(&param));
        if param.child_token(SyntaxKind::Ellipsis).is_some() {
            ty = JType::Array(Box::new(ty));
        }
        params.push(Param {
            name,
            ty,
            synthetic: false,
            synthetic_flags: 0,
            param_flags: parse_modifiers(&param) & ACC_FINAL,
        });
    }
    params
}

fn make_descriptor(params: &[Param], return_ty: &JType) -> String {
    let mut descriptor = String::from("(");
    for param in params {
        descriptor.push_str(&param.ty.descriptor());
    }
    descriptor.push(')');
    descriptor.push_str(&return_ty.descriptor());
    descriptor
}

fn parse_modifiers(node: &SyntaxNode) -> u16 {
    let mut flags = 0u16;
    for modifier in node.children_nodes(SyntaxKind::Modifier) {
        let Some(token) = modifier.first_token() else {
            continue;
        };
        flags |= match token.kind() {
            SyntaxKind::KwPublic => ACC_PUBLIC,
            SyntaxKind::KwPrivate => ACC_PRIVATE,
            SyntaxKind::KwProtected => ACC_PROTECTED,
            SyntaxKind::KwStatic => ACC_STATIC,
            SyntaxKind::KwFinal => ACC_FINAL,
            SyntaxKind::KwAbstract => ACC_ABSTRACT,
            SyntaxKind::KwNative => ACC_NATIVE,
            SyntaxKind::KwSynchronized => ACC_SYNCHRONIZED,
            SyntaxKind::KwTransient => ACC_TRANSIENT,
            SyntaxKind::KwVolatile => ACC_VOLATILE,
            SyntaxKind::KwStrictfp => 0,
            _ => 0,
        };
    }
    flags
}

fn trailing_array_dims(node: &SyntaxNode) -> usize {
    node.children()
        .iter()
        .filter_map(|child| child.as_token())
        .filter(|token| token.kind() == SyntaxKind::LBracket)
        .count()
}

fn wrap_array(ty: JType, dims: usize) -> JType {
    let mut result = ty;
    for _ in 0..dims {
        result = JType::Array(Box::new(result));
    }
    result
}

fn type_from_ref(node: &SyntaxNode, ctx: &mut ExtractContext<'_>) -> JType {
    let concrete = if node.kind() == SyntaxKind::TypeRef {
        node.children()
            .iter()
            .filter_map(sprocket_cst::SyntaxElement::as_node)
            .find(|child| child.kind() != SyntaxKind::Annotation)
            .unwrap_or(node)
    } else {
        node
    };
    match concrete.kind() {
        SyntaxKind::PrimitiveType => {
            let text = concrete
                .first_token()
                .map(|token| token.text().to_string())
                .unwrap_or_default();
            match text.as_str() {
                "byte" => JType::Byte,
                "short" => JType::Short,
                "char" => JType::Char,
                "int" => JType::Int,
                "long" => JType::Long,
                "float" => JType::Float,
                "double" => JType::Double,
                "boolean" => JType::Boolean,
                _ => JType::Int,
            }
        }
        SyntaxKind::VoidType => JType::Void,
        SyntaxKind::NamedType => {
            let name = concrete
                .child_node(SyntaxKind::QualifiedName)
                .map_or_else(String::new, |name| non_trivia_text(&name));
            if let Some(erased) = ctx.type_var_erasures.get(&name) {
                return erased.clone();
            }
            let internal = ctx
                .local_types
                .get(&name)
                .cloned()
                .unwrap_or_else(|| ctx.resolver.resolve_name(&name));
            JType::Object(internal)
        }
        SyntaxKind::ArrayType => {
            let element = concrete
                .child_node(SyntaxKind::TypeRef)
                .map_or(JType::Object("java/lang/Object".into()), |ty| {
                    type_from_ref(&ty, ctx)
                });
            JType::Array(Box::new(element))
        }
        _ => {
            ctx.error(concrete, "unsupported type syntax");
            JType::Object("java/lang/Object".into())
        }
    }
}

fn is_interface_type_name(internal: &str) -> bool {
    let simple = internal.rsplit('/').next().unwrap_or(internal);
    matches!(
        simple,
        "Comparable"
            | "Runnable"
            | "Serializable"
            | "Cloneable"
            | "Iterable"
            | "Collection"
            | "List"
            | "Set"
            | "Map"
            | "SortedMap"
            | "NavigableMap"
            | "SortedSet"
            | "NavigableSet"
            | "Queue"
            | "Deque"
            | "Iterator"
            | "ListIterator"
            | "CharSequence"
            | "AutoCloseable"
            | "Closeable"
            | "Appendable"
            | "Readable"
            | "Flushable"
            | "Function"
            | "BiFunction"
            | "Consumer"
            | "BiConsumer"
            | "Supplier"
            | "Predicate"
            | "BiPredicate"
            | "UnaryOperator"
            | "BinaryOperator"
            | "Callable"
            | "Future"
            | "TypeElement"
            | "Element"
            | "Annotation"
            | "AnnotatedElement"
            | "GenericDeclaration"
            | "Type"
            | "TypeVariable"
            | "ParameterizedType"
            | "WildcardType"
            | "GenericArrayType"
            | "JavaFileObject"
            | "FileObject"
            | "Processor"
            | "RoundEnvironment"
            | "DiagnosticListener"
            | "JavaFileManager"
    )
}

fn type_ref_concrete(node: &SyntaxNode) -> SyntaxNode {
    if node.kind() == SyntaxKind::TypeRef {
        node.children()
            .iter()
            .filter_map(sprocket_cst::SyntaxElement::as_node)
            .find(|child| child.kind() != SyntaxKind::Annotation)
            .cloned()
            .unwrap_or_else(|| node.clone())
    } else {
        node.clone()
    }
}

fn type_signature(node: &SyntaxNode, ctx: &ExtractContext<'_>) -> String {
    let concrete = type_ref_concrete(node);
    match concrete.kind() {
        SyntaxKind::PrimitiveType => {
            let text = concrete
                .first_token()
                .map(|token| token.text().to_string())
                .unwrap_or_default();
            match text.as_str() {
                "byte" => "B".into(),
                "short" => "S".into(),
                "char" => "C".into(),
                "int" => "I".into(),
                "long" => "J".into(),
                "float" => "F".into(),
                "double" => "D".into(),
                "boolean" => "Z".into(),
                _ => "I".into(),
            }
        }
        SyntaxKind::VoidType => "V".into(),
        SyntaxKind::ArrayType => {
            let element = concrete.child_node(SyntaxKind::TypeRef).map_or_else(
                || "Ljava/lang/Object;".to_string(),
                |ty| type_signature(&ty, ctx),
            );
            format!("[{element}")
        }
        SyntaxKind::NamedType => {
            let name = concrete
                .child_node(SyntaxKind::QualifiedName)
                .map_or_else(String::new, |name| non_trivia_text(&name));
            if ctx.type_var_names.iter().any(|var| var == &name) {
                return format!("T{name};");
            }
            let internal = ctx
                .local_types
                .get(&name)
                .cloned()
                .unwrap_or_else(|| ctx.resolver.resolve_name(&name));
            let mut signature = format!("L{internal};");
            if let Some(args) = concrete.child_node(SyntaxKind::TypeArgs)
                && let Some(list) = args.child_node(SyntaxKind::TypeArgList)
            {
                let mut args_signature = String::new();
                for arg in list.children_nodes(SyntaxKind::TypeArg) {
                    args_signature.push_str(&type_arg_signature(&arg, ctx));
                }
                if !args_signature.is_empty() {
                    signature = format!("L{internal}<{args_signature}>;");
                }
            }
            signature
        }
        _ => "Ljava/lang/Object;".into(),
    }
}

fn type_arg_signature(node: &SyntaxNode, ctx: &ExtractContext<'_>) -> String {
    if let Some(wildcard) = node.child_node(SyntaxKind::WildcardType) {
        if wildcard.child_token(SyntaxKind::KwExtends).is_some() {
            return wildcard.child_node(SyntaxKind::TypeRef).map_or_else(
                || "*".to_string(),
                |ty| format!("+{}", type_signature(&ty, ctx)),
            );
        }
        if wildcard.child_token(SyntaxKind::KwSuper).is_some() {
            return wildcard.child_node(SyntaxKind::TypeRef).map_or_else(
                || "*".to_string(),
                |ty| format!("-{}", type_signature(&ty, ctx)),
            );
        }
        return "*".into();
    }
    node.child_node(SyntaxKind::TypeRef)
        .map_or_else(|| "*".into(), |ty| type_signature(&ty, ctx))
}

fn type_params_signature(list: &SyntaxNode, ctx: &ExtractContext<'_>) -> String {
    let mut out = String::from("<");
    for param in list.children_nodes(SyntaxKind::TypeParam) {
        let Some(name) = param.child_token(SyntaxKind::Ident) else {
            continue;
        };
        out.push_str(name.text());
        let bounds: Vec<SyntaxNode> = param.children_nodes(SyntaxKind::TypeRef);
        if bounds.is_empty() {
            out.push_str(":Ljava/lang/Object;");
            continue;
        }
        let first = &bounds[0];
        let first_internal = {
            let concrete = type_ref_concrete(first);
            if concrete.kind() == SyntaxKind::NamedType {
                let name = concrete
                    .child_node(SyntaxKind::QualifiedName)
                    .map_or_else(String::new, |name| non_trivia_text(&name));
                Some(ctx.resolver.resolve_name(&name))
            } else {
                None
            }
        };
        let first_is_interface = first_internal.as_deref().is_some_and(|internal| {
            ctx.resolver.interface_types.contains(internal) || is_interface_type_name(internal)
        });
        if first_is_interface {
            out.push(':');
            for bound in &bounds {
                out.push(':');
                out.push_str(&type_signature(bound, ctx));
            }
        } else {
            out.push(':');
            out.push_str(&type_signature(first, ctx));
            for bound in &bounds[1..] {
                out.push(':');
                out.push_str(&type_signature(bound, ctx));
            }
        }
    }
    out.push('>');
    out
}

fn type_ref_has_generics(node: &SyntaxNode, ctx: &ExtractContext<'_>) -> bool {
    let concrete = type_ref_concrete(node);
    match concrete.kind() {
        SyntaxKind::ArrayType => concrete
            .child_node(SyntaxKind::TypeRef)
            .is_some_and(|ty| type_ref_has_generics(&ty, ctx)),
        SyntaxKind::NamedType => {
            let name = concrete
                .child_node(SyntaxKind::QualifiedName)
                .map_or_else(String::new, |name| non_trivia_text(&name));
            if ctx.type_var_names.iter().any(|var| var == &name) {
                return true;
            }
            concrete.child_node(SyntaxKind::TypeArgs).is_some()
        }
        _ => false,
    }
}

fn enter_type_params(node: &SyntaxNode, ctx: &mut ExtractContext<'_>) -> Option<String> {
    let list = node.child_node(SyntaxKind::TypeParamList)?;
    for param in list.children_nodes(SyntaxKind::TypeParam) {
        if let Some(name) = param.child_token(SyntaxKind::Ident) {
            let text = name.text().to_string();
            ctx.type_var_names.push(text.clone());
            ctx.type_var_erasures
                .insert(text, JType::Object("java/lang/Object".into()));
        }
    }
    for _ in 0..4 {
        let mut erasures = Vec::new();
        for param in list.children_nodes(SyntaxKind::TypeParam) {
            let Some(name) = param.child_token(SyntaxKind::Ident) else {
                continue;
            };
            let erased = param
                .children_nodes(SyntaxKind::TypeRef)
                .first()
                .map_or_else(
                    || JType::Object("java/lang/Object".into()),
                    |ty| type_from_ref(ty, ctx),
                );
            erasures.push((name.text().to_string(), erased));
        }
        let mut changed = false;
        for (name, ty) in erasures {
            if ctx.type_var_erasures.get(&name) != Some(&ty) {
                ctx.type_var_erasures.insert(name, ty);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    Some(type_params_signature(&list, ctx))
}

fn extract_throws(node: &SyntaxNode, ctx: &mut ExtractContext<'_>) -> (Vec<String>, Vec<String>) {
    let mut thrown = Vec::new();
    let mut signatures = Vec::new();
    if let Some(clause) = node.child_node(SyntaxKind::ThrowsClause) {
        let types = clause.child_node(SyntaxKind::TypeList).map_or_else(
            || clause.children_nodes(SyntaxKind::TypeRef),
            |list| list.children_nodes(SyntaxKind::TypeRef),
        );
        for ty in types {
            match type_from_ref(&ty, ctx) {
                JType::Object(name) => thrown.push(name),
                other => thrown.push(other.descriptor()),
            }
            signatures.push(format!("^{}", type_signature(&ty, ctx)));
        }
    }
    (thrown, signatures)
}

fn params_signature(node: &SyntaxNode, ctx: &ExtractContext<'_>) -> String {
    let mut out = String::from("(");
    if let Some(list) = node.child_node(SyntaxKind::ParamList) {
        for param in list.children_nodes(SyntaxKind::Param) {
            if param.child_token(SyntaxKind::Ident).is_none() {
                continue;
            }
            let sig = param.child_node(SyntaxKind::TypeRef).map_or_else(
                || "Ljava/lang/Object;".to_string(),
                |ty| type_signature(&ty, ctx),
            );
            let mut prefix = String::new();
            let dims = trailing_array_dims(&param);
            for _ in 0..dims {
                prefix.push('[');
            }
            if param.child_token(SyntaxKind::Ellipsis).is_some() {
                prefix.push('[');
            }
            out.push_str(&prefix);
            out.push_str(&sig);
        }
    }
    out.push(')');
    out
}

fn method_signature(
    node: &SyntaxNode,
    ctx: &ExtractContext<'_>,
    type_params_sig: Option<&str>,
    return_ty: &JType,
    descriptor: &str,
    throws_signatures: &[String],
    throws_generic: bool,
) -> Option<String> {
    let params = params_signature(node, ctx);
    let return_sig = if *return_ty == JType::Void && node.kind() == SyntaxKind::ConstructorDecl {
        "V".to_string()
    } else {
        node.child_node(SyntaxKind::TypeRef)
            .map_or_else(|| return_ty.descriptor(), |ty| type_signature(&ty, ctx))
    };
    let mut base = String::new();
    if let Some(tp) = type_params_sig {
        base.push_str(tp);
    }
    base.push_str(&params);
    base.push_str(&return_sig);
    if base == descriptor && !throws_generic {
        return None;
    }
    for throw in throws_signatures {
        base.push_str(throw);
    }
    Some(base)
}

pub(crate) fn jtype_from_descriptor(descriptor: &str) -> JType {
    let mut index = 0usize;
    parse_descriptor_type(descriptor.as_bytes(), &mut index)
}

pub(crate) fn jtypes_from_descriptor(descriptor: &str) -> Vec<JType> {
    let bytes = descriptor.as_bytes();
    let mut index = 0usize;
    let mut result = Vec::new();
    while index < bytes.len() {
        result.push(parse_descriptor_type(bytes, &mut index));
    }
    result
}

fn parse_descriptor_type(bytes: &[u8], index: &mut usize) -> JType {
    if *index >= bytes.len() {
        return JType::Void;
    }
    match bytes[*index] {
        b'V' => {
            *index += 1;
            JType::Void
        }
        b'Z' => {
            *index += 1;
            JType::Boolean
        }
        b'B' => {
            *index += 1;
            JType::Byte
        }
        b'S' => {
            *index += 1;
            JType::Short
        }
        b'C' => {
            *index += 1;
            JType::Char
        }
        b'I' => {
            *index += 1;
            JType::Int
        }
        b'J' => {
            *index += 1;
            JType::Long
        }
        b'F' => {
            *index += 1;
            JType::Float
        }
        b'D' => {
            *index += 1;
            JType::Double
        }
        b'[' => {
            *index += 1;
            JType::Array(Box::new(parse_descriptor_type(bytes, index)))
        }
        b'L' => {
            *index += 1;
            let start = *index;
            while *index < bytes.len() && bytes[*index] != b';' {
                *index += 1;
            }
            let name = String::from_utf8_lossy(&bytes[start..*index]).into_owned();
            if *index < bytes.len() {
                *index += 1;
            }
            JType::Object(name)
        }
        _ => {
            *index += 1;
            JType::Object("java/lang/Object".into())
        }
    }
}

fn extract_block(node: &SyntaxNode, ctx: &mut ExtractContext<'_>) -> Option<Block> {
    let line = ctx.lines.line(node.range().start());
    let closing_line = node
        .child_token(SyntaxKind::RBrace)
        .map_or(line, |token| ctx.lines.line(token.range().start()));
    let mut statements = Vec::new();
    for statement in node.children_nodes(SyntaxKind::Statement) {
        if let Some(stmt) = extract_statement(&statement, ctx) {
            statements.push(stmt);
        }
    }
    Some(Block {
        statements,
        closing_line,
    })
}

fn extract_statement(node: &SyntaxNode, ctx: &mut ExtractContext<'_>) -> Option<Stmt> {
    let concrete = node.first_child_node()?;
    let line = ctx.lines.line(concrete.range().start());
    match concrete.kind() {
        SyntaxKind::Block => extract_block(concrete, ctx).map(Stmt::Block),
        SyntaxKind::LocalVarDeclStmt => {
            let ty = match concrete.child_node(SyntaxKind::TypeRef) {
                Some(ty) => type_from_ref(&ty, ctx),
                None => {
                    ctx.error(concrete, "missing variable type");
                    JType::Object("java/lang/Object".into())
                }
            };
            let declarations = extract_local_declarations(concrete, ctx);
            Some(Stmt::LocalVar {
                ty,
                declarations,
                line,
            })
        }
        SyntaxKind::ExprStmt => {
            let expr = concrete.child_node(SyntaxKind::Expr)?;
            let expr = extract_expr(&expr, ctx)?;
            Some(Stmt::Expr { expr, line })
        }
        SyntaxKind::ReturnStmt => {
            let value = match concrete.child_node(SyntaxKind::Expr) {
                Some(expr) => Some(extract_expr(&expr, ctx)?),
                None => None,
            };
            Some(Stmt::Return { value, line })
        }
        SyntaxKind::IfStmt => {
            let cond = extract_expr(&concrete.child_node(SyntaxKind::Expr)?, ctx)?;
            let then_statement = concrete
                .children_nodes(SyntaxKind::Statement)
                .into_iter()
                .next()
                .and_then(|statement| extract_statement(&statement, ctx))
                .map_or_else(|| Box::new(Stmt::Empty), Box::new);
            let else_branch = concrete
                .child_node(SyntaxKind::ElseClause)
                .and_then(|clause| clause.child_node(SyntaxKind::Statement))
                .and_then(|statement| extract_statement(&statement, ctx))
                .map(Box::new);
            Some(Stmt::If {
                cond,
                then_branch: then_statement,
                else_branch,
                line,
            })
        }
        SyntaxKind::WhileStmt => {
            let cond = extract_expr(&concrete.child_node(SyntaxKind::Expr)?, ctx)?;
            let body = concrete
                .child_node(SyntaxKind::Statement)
                .and_then(|statement| extract_statement(&statement, ctx))
                .map_or_else(|| Box::new(Stmt::Empty), Box::new);
            Some(Stmt::While { cond, body, line })
        }
        SyntaxKind::DoWhileStmt => {
            let body = concrete
                .child_node(SyntaxKind::Statement)
                .and_then(|statement| extract_statement(&statement, ctx))
                .map_or_else(|| Box::new(Stmt::Empty), Box::new);
            let cond = extract_expr(&concrete.child_node(SyntaxKind::Expr)?, ctx)?;
            Some(Stmt::DoWhile { body, cond, line })
        }
        SyntaxKind::ForStmt => {
            let mut init = Vec::new();
            if let Some(for_init) = concrete.child_node(SyntaxKind::ForInit) {
                if let Some(decl) = for_init.child_node(SyntaxKind::LocalVarDeclNoSemi) {
                    let ty = decl
                        .child_node(SyntaxKind::TypeRef)
                        .map_or(JType::Object("java/lang/Object".into()), |ty| {
                            type_from_ref(&ty, ctx)
                        });
                    let declarations = extract_local_declarations(&decl, ctx);
                    init.push(Stmt::LocalVar {
                        ty,
                        declarations,
                        line,
                    });
                } else if let Some(list) = for_init.child_node(SyntaxKind::ExprList) {
                    for expr in list.children_nodes(SyntaxKind::Expr) {
                        if let Some(expr) = extract_expr(&expr, ctx) {
                            init.push(Stmt::Expr { expr, line });
                        }
                    }
                }
            }
            let cond = concrete
                .child_node(SyntaxKind::Expr)
                .and_then(|expr| extract_expr(&expr, ctx));
            let mut update = Vec::new();
            for list in concrete.children_nodes(SyntaxKind::ExprList) {
                for expr in list.children_nodes(SyntaxKind::Expr) {
                    if let Some(expr) = extract_expr(&expr, ctx) {
                        update.push(expr);
                    }
                }
            }
            let body = concrete
                .child_node(SyntaxKind::Statement)
                .and_then(|statement| extract_statement(&statement, ctx))
                .map_or_else(|| Box::new(Stmt::Empty), Box::new);
            Some(Stmt::For {
                init,
                cond,
                update,
                body,
                line,
            })
        }
        SyntaxKind::BreakStmt => Some(Stmt::Break { line }),
        SyntaxKind::ContinueStmt => Some(Stmt::Continue { line }),
        SyntaxKind::AssertStmt => {
            let mut exprs = concrete.children_nodes(SyntaxKind::Expr).into_iter();
            let cond = exprs.next()?;
            let cond = extract_expr(&cond, ctx)?;
            let message = exprs.next().and_then(|expr| extract_expr(&expr, ctx));
            Some(Stmt::Assert {
                cond,
                message,
                line,
            })
        }
        SyntaxKind::SwitchStmt => {
            let selector = concrete.child_node(SyntaxKind::Expr)?;
            let selector = extract_expr(&selector, ctx)?;
            let mut cases = Vec::new();
            for case in concrete.children_nodes(SyntaxKind::SwitchCase) {
                let label_node = case.child_node(SyntaxKind::SwitchLabel);
                let mut labels = Vec::new();
                if let Some(label_node) = label_node {
                    if label_node.child_token(SyntaxKind::KwDefault).is_some() {
                        labels.push(None);
                    } else if let Some(list) = label_node.child_node(SyntaxKind::ExprList) {
                        for expr in list.children_nodes(SyntaxKind::Expr) {
                            if let Some(expr) = extract_expr(&expr, ctx) {
                                labels.push(Some(expr));
                            }
                        }
                    } else if let Some(expr) = label_node.child_node(SyntaxKind::Expr) {
                        if let Some(expr) = extract_expr(&expr, ctx) {
                            labels.push(Some(expr));
                        }
                    }
                }
                let mut statements = Vec::new();
                for statement in case.children_nodes(SyntaxKind::Statement) {
                    if let Some(stmt) = extract_statement(&statement, ctx) {
                        statements.push(stmt);
                    }
                }
                cases.push(SwitchCaseDecl { labels, statements });
            }
            Some(Stmt::Switch {
                selector,
                cases,
                line,
            })
        }
        SyntaxKind::ThrowStmt => {
            let value = concrete.child_node(SyntaxKind::Expr)?;
            let value = extract_expr(&value, ctx)?;
            Some(Stmt::Throw { value, line })
        }
        SyntaxKind::TryStmt => {
            let mut resources = Vec::new();
            if let Some(list) = concrete.child_node(SyntaxKind::ResourceList) {
                for resource in list.children_nodes(SyntaxKind::Resource) {
                    let Some(inner) = resource.first_child_node() else {
                        continue;
                    };
                    if inner.kind() == SyntaxKind::LocalVarDeclNoSemi {
                        let ty = inner
                            .child_node(SyntaxKind::TypeRef)
                            .map(|ty| type_from_ref(&ty, ctx));
                        let (name, init, dims, line) = inner
                            .child_node(SyntaxKind::VarDeclList)
                            .and_then(|decls| {
                                decls
                                    .children_nodes(SyntaxKind::VarDeclarator)
                                    .into_iter()
                                    .next()
                            })
                            .map_or((None, None, 0, line), |decl| {
                                let name = decl
                                    .child_token(SyntaxKind::Ident)
                                    .map(|t| t.text().to_string());
                                let dims = trailing_array_dims(&decl);
                                let init = decl
                                    .child_node(SyntaxKind::Expr)
                                    .and_then(|e| extract_expr(&e, ctx));
                                (name, init, dims, ctx.lines.line(decl.range().start()))
                            });
                        resources.push(ResourceDecl {
                            ty: ty.map(|ty| wrap_array(ty, dims)),
                            name,
                            init,
                            line,
                        });
                    } else if let Some(expr) = extract_expr(inner, ctx) {
                        resources.push(ResourceDecl {
                            ty: None,
                            name: None,
                            init: Some(expr),
                            line,
                        });
                    }
                }
            }
            let body_node = concrete.child_node(SyntaxKind::Block)?;
            let body = extract_block(&body_node, ctx)?;
            let mut catches = Vec::new();
            for clause in concrete.children_nodes(SyntaxKind::CatchClause) {
                let ty_node = clause
                    .child_node(SyntaxKind::TypeList)
                    .and_then(|list| list.children_nodes(SyntaxKind::TypeRef).into_iter().next())
                    .or_else(|| clause.child_node(SyntaxKind::TypeRef));
                let ty = ty_node.map_or(JType::Object("java/lang/Throwable".into()), |ty| {
                    type_from_ref(&ty, ctx)
                });
                let name = clause
                    .child_token(SyntaxKind::Ident)
                    .map_or_else(String::new, |token| token.text().to_string());
                let catch_body = clause
                    .child_node(SyntaxKind::Block)
                    .and_then(|block| extract_block(&block, ctx))
                    .unwrap_or(Block {
                        statements: Vec::new(),
                        closing_line: line,
                    });
                let catch_line = clause
                    .child_token(SyntaxKind::KwCatch)
                    .map_or(line, |token| ctx.lines.line(token.range().start()));
                catches.push(CatchClause {
                    ty,
                    name,
                    body: catch_body,
                    line: catch_line,
                });
            }
            let finally = concrete
                .child_node(SyntaxKind::FinallyClause)
                .and_then(|clause| clause.child_node(SyntaxKind::Block))
                .and_then(|block| extract_block(&block, ctx));
            let end_line = ctx.lines.line(concrete.range().end().saturating_sub(1));
            Some(Stmt::Try {
                resources,
                body,
                catches,
                finally,
                end_line,
                line,
            })
        }
        SyntaxKind::EmptyStmt => Some(Stmt::Empty),
        SyntaxKind::EnhancedForStmt => {
            let var_ty = match concrete.child_node(SyntaxKind::TypeRef) {
                Some(ty) => type_from_ref(&ty, ctx),
                None => {
                    ctx.error(concrete, "missing enhanced for variable type");
                    JType::Object("java/lang/Object".into())
                }
            };
            let var_name = concrete
                .child_token(SyntaxKind::Ident)
                .map_or_else(String::new, |token| token.text().to_string());
            let iterable = concrete.child_node(SyntaxKind::Expr)?;
            let iterable = extract_expr(&iterable, ctx)?;
            let body = concrete
                .child_node(SyntaxKind::Statement)
                .and_then(|statement| extract_statement(&statement, ctx))
                .map_or_else(|| Box::new(Stmt::Empty), Box::new);
            Some(Stmt::EnhancedFor {
                var_name,
                var_ty,
                iterable,
                body,
                line,
            })
        }
        SyntaxKind::TypeDecl => {
            let class_node = concrete.first_child_node()?;
            let local_name = class_node
                .child_token(SyntaxKind::Ident)
                .map_or_else(String::new, |token| token.text().to_string());
            let local_index = {
                let count = ctx
                    .local_class_counts
                    .entry(local_name.clone())
                    .or_insert(0);
                *count += 1;
                *count
            };
            let enclosing = ctx.current_method.clone();
            let parent = NestedOuter {
                internal: ctx.current_class.clone(),
                nest_root: ctx.current_nest_root.clone(),
                parent_is_interface: false,
                local: true,
                local_index,
                enclosing_method: enclosing
                    .as_ref()
                    .map(|(method, desc, _)| (method.clone(), desc.clone())),
                enclosing_static: enclosing
                    .as_ref()
                    .is_some_and(|(_, _, is_static)| *is_static),
            };
            let local_internal = format!("{}${}{}", ctx.current_class, local_index, local_name);
            ctx.local_types.insert(local_name.clone(), local_internal);
            let package = ctx.resolver.package.clone();
            let source_file = ctx
                .source_name
                .rsplit('/')
                .next()
                .unwrap_or(ctx.source_name)
                .to_string();
            let mut local_nested = Vec::new();
            let extracted = match class_node.kind() {
                SyntaxKind::ClassDecl => extract_class(
                    class_node,
                    &package,
                    &source_file,
                    Some(&parent),
                    ctx,
                    &mut local_nested,
                ),
                SyntaxKind::EnumDecl => extract_enum(
                    class_node,
                    &package,
                    &source_file,
                    Some(&parent),
                    ctx,
                    &mut local_nested,
                ),
                SyntaxKind::InterfaceDecl | SyntaxKind::AnnotationTypeDecl => extract_interface(
                    class_node,
                    &package,
                    &source_file,
                    class_node.kind() == SyntaxKind::AnnotationTypeDecl,
                    Some(&parent),
                    ctx,
                    &mut local_nested,
                ),
                _ => None,
            };
            if let Some(local_class) = extracted {
                ctx.local_classes.push(local_class);
                ctx.local_classes.extend(local_nested);
            }
            Some(Stmt::Empty)
        }
        other => {
            ctx.error(
                concrete,
                format!("statement `{other:?}` is not supported by the built-in compiler"),
            );
            None
        }
    }
}

fn extract_local_declarations(
    node: &SyntaxNode,
    ctx: &mut ExtractContext<'_>,
) -> Vec<LocalDeclaration> {
    let mut declarations = Vec::new();
    let Some(list) = node.child_node(SyntaxKind::VarDeclList) else {
        return declarations;
    };
    for declarator in list.children_nodes(SyntaxKind::VarDeclarator) {
        let Some(name) = declarator.child_token(SyntaxKind::Ident) else {
            continue;
        };
        let init = declarator
            .child_node(SyntaxKind::Expr)
            .and_then(|expr| extract_expr(&expr, ctx));
        declarations.push(LocalDeclaration {
            name: name.text().to_string(),
            dims: trailing_array_dims(&declarator),
            init,
            line: ctx.lines.line(declarator.range().start()),
        });
    }
    declarations
}

fn extract_expr(node: &SyntaxNode, ctx: &mut ExtractContext<'_>) -> Option<Expr> {
    let concrete = if node.kind() == SyntaxKind::Expr {
        node.first_child_node().unwrap_or(node)
    } else {
        node
    };
    let line = ctx.lines.line(concrete.range().start());
    match concrete.kind() {
        SyntaxKind::LiteralExpr => {
            let literal = concrete.child_node(SyntaxKind::Literal)?;
            let token = literal.first_token()?;
            match token.kind() {
                SyntaxKind::IntLiteral => Some(Expr::IntLit(parse_int(token.text())? as i32, line)),
                SyntaxKind::LongLiteral => Some(Expr::LongLit(parse_int(token.text())?, line)),
                SyntaxKind::FloatLiteral => {
                    Some(Expr::FloatLit(parse_float(token.text())?.to_bits(), line))
                }
                SyntaxKind::DoubleLiteral => {
                    Some(Expr::DoubleLit(parse_double(token.text())?.to_bits(), line))
                }
                SyntaxKind::CharLiteral => {
                    Some(Expr::CharLit(parse_char(token.text())? as u16, line))
                }
                SyntaxKind::StringLiteral => {
                    Some(Expr::StringLit(parse_string(token.text())?, line))
                }
                SyntaxKind::KwTrue => Some(Expr::BoolLit(true, line)),
                SyntaxKind::KwFalse => Some(Expr::BoolLit(false, line)),
                SyntaxKind::KwNull => Some(Expr::NullLit(line)),
                other => {
                    ctx.error(concrete, format!("unsupported literal `{other:?}`"));
                    None
                }
            }
        }
        SyntaxKind::NameExpr => {
            let token = concrete.child_token(SyntaxKind::Ident)?;
            Some(Expr::Name(token.text().to_string(), line))
        }
        SyntaxKind::ThisExpr => Some(Expr::This(line)),
        SyntaxKind::SuperExpr => Some(Expr::Super(line)),
        SyntaxKind::ParenExpr => {
            let inner = concrete.child_node(SyntaxKind::Expr)?;
            extract_expr(&inner, ctx)
        }
        SyntaxKind::FieldAccessExpr => {
            let receiver = concrete.child_node(SyntaxKind::Expr)?;
            let receiver = extract_expr(&receiver, ctx)?;
            let member = concrete
                .child_token(SyntaxKind::Ident)
                .map(|token| token.text().to_string())
                .or_else(|| {
                    concrete
                        .child_node(SyntaxKind::NameExpr)
                        .and_then(|node| node.first_token().map(|token| token.text().to_string()))
                })?;
            if member == "this" {
                if let Expr::Name(name, _) = &receiver {
                    return Some(Expr::QualifiedThis(name.clone(), line));
                }
                return Some(Expr::This(line));
            }
            if member == "super" {
                if let Expr::Name(name, _) = &receiver {
                    return Some(Expr::QualifiedSuper(name.clone(), line));
                }
                return Some(Expr::Super(line));
            }
            Some(Expr::Field {
                receiver: Box::new(receiver),
                name: member,
                line,
            })
        }
        SyntaxKind::ClassLiteralExpr => {
            let ty = concrete
                .child_node(SyntaxKind::TypeRef)
                .map_or(JType::Object("java/lang/Object".into()), |ty| {
                    type_from_ref(&ty, ctx)
                });
            Some(Expr::ClassLit { ty, line })
        }
        SyntaxKind::CallExpr => {
            let callee = concrete.child_node(SyntaxKind::Expr)?;
            let callee = extract_expr(&callee, ctx)?;
            let mut args = Vec::new();
            if let Some(list) = concrete.child_node(SyntaxKind::ArgList) {
                for arg in list.children_nodes(SyntaxKind::Expr) {
                    if let Some(arg) = extract_expr(&arg, ctx) {
                        args.push(arg);
                    }
                }
            }
            Some(Expr::Call {
                callee: Box::new(callee),
                args,
                line,
            })
        }
        SyntaxKind::NewExpr => {
            let receiver = concrete
                .child_node(SyntaxKind::Expr)
                .and_then(|expr| extract_expr(&expr, ctx))
                .map(Box::new);
            let ty = concrete.child_node(SyntaxKind::TypeRef)?;
            let type_name = type_from_ref(&ty, ctx);
            let type_name = match type_name {
                JType::Object(name) => name,
                other => {
                    ctx.error(
                        concrete,
                        format!("unsupported `new` type {}", other.descriptor()),
                    );
                    return None;
                }
            };
            let mut args = Vec::new();
            if let Some(list) = concrete.child_node(SyntaxKind::ArgList) {
                for arg in list.children_nodes(SyntaxKind::Expr) {
                    if let Some(arg) = extract_expr(&arg, ctx) {
                        args.push(arg);
                    }
                }
            }
            if concrete.child_node(SyntaxKind::ClassBody).is_some() {
                ctx.error(concrete, "anonymous classes are not supported");
                return None;
            }
            Some(Expr::New {
                receiver,
                type_name,
                args,
                line,
            })
        }
        SyntaxKind::NewArrayExpr => {
            let element = concrete
                .child_node(SyntaxKind::TypeRef)
                .map_or(JType::Int, |ty| type_from_ref(&ty, ctx));
            let mut dims = Vec::new();
            for dim in concrete.children_nodes(SyntaxKind::ArrayDim) {
                let size = dim
                    .child_node(SyntaxKind::Expr)
                    .and_then(|expr| extract_expr(&expr, ctx));
                dims.push(size);
            }
            let init = concrete
                .child_node(SyntaxKind::ArrayInit)
                .map(|init| extract_array_init_elements(&init, ctx));
            Some(Expr::NewArray {
                element,
                dims,
                init,
                line,
            })
        }
        SyntaxKind::ArrayAccessExpr => {
            let mut exprs = concrete.children_nodes(SyntaxKind::Expr);
            if exprs.len() < 2 {
                return None;
            }
            let index = exprs.pop()?;
            let array = exprs.pop()?;
            Some(Expr::ArrayAccess {
                array: Box::new(extract_expr(&array, ctx)?),
                index: Box::new(extract_expr(&index, ctx)?),
                line,
            })
        }
        SyntaxKind::ArrayInit => {
            let elements = extract_array_init_elements(concrete, ctx);
            Some(Expr::ArrayInit { elements, line })
        }
        SyntaxKind::InstanceofExpr => {
            let value = concrete.child_node(SyntaxKind::Expr)?;
            let ty = concrete.child_node(SyntaxKind::TypeRef)?;
            Some(Expr::Instanceof {
                value: Box::new(extract_expr(&value, ctx)?),
                ty: type_from_ref(&ty, ctx),
                line,
            })
        }
        SyntaxKind::UnaryExpr => {
            let op_node = concrete.child_node(SyntaxKind::UnaryOp)?;
            let op = match op_node.first_token()?.text() {
                "+" => UnaryOp::Plus,
                "-" => UnaryOp::Minus,
                "!" => UnaryOp::Not,
                "~" => UnaryOp::BitNot,
                "++" => UnaryOp::PreInc,
                "--" => UnaryOp::PreDec,
                _ => return None,
            };
            let expr = extract_expr(&concrete.child_node(SyntaxKind::Expr)?, ctx)?;
            Some(Expr::Unary {
                op,
                expr: Box::new(expr),
                line,
            })
        }
        SyntaxKind::PostfixExpr => {
            let op_node = concrete.child_node(SyntaxKind::PostfixOp)?;
            let op = match op_node.first_token()?.text() {
                "++" => UnaryOp::PostInc,
                "--" => UnaryOp::PostDec,
                _ => return None,
            };
            let expr = extract_expr(&concrete.child_node(SyntaxKind::Expr)?, ctx)?;
            Some(Expr::Unary {
                op,
                expr: Box::new(expr),
                line,
            })
        }
        SyntaxKind::BinaryExpr => {
            let mut exprs = concrete.children_nodes(SyntaxKind::Expr);
            if exprs.len() < 2 {
                return None;
            }
            let rhs = exprs.pop()?;
            let lhs = exprs.pop()?;
            let op_node = concrete.child_node(SyntaxKind::BinaryOp)?;
            let op = match op_node.first_token()?.text() {
                "+" => BinOp::Add,
                "-" => BinOp::Sub,
                "*" => BinOp::Mul,
                "/" => BinOp::Div,
                "%" => BinOp::Rem,
                "<<" => BinOp::Shl,
                ">>" => BinOp::Shr,
                ">>>" => BinOp::Ushr,
                "&" => BinOp::And,
                "|" => BinOp::Or,
                "^" => BinOp::Xor,
                "==" => BinOp::Eq,
                "!=" => BinOp::Ne,
                "<" => BinOp::Lt,
                "<=" => BinOp::Le,
                ">" => BinOp::Gt,
                ">=" => BinOp::Ge,
                "&&" => BinOp::AndAnd,
                "||" => BinOp::OrOr,
                _ => return None,
            };
            Some(Expr::Binary {
                op,
                lhs: Box::new(extract_expr(&lhs, ctx)?),
                rhs: Box::new(extract_expr(&rhs, ctx)?),
                line,
            })
        }
        SyntaxKind::AssignmentExpr => {
            let mut exprs = concrete.children_nodes(SyntaxKind::Expr);
            if exprs.len() < 2 {
                return None;
            }
            let rhs = exprs.pop()?;
            let lhs = exprs.pop()?;
            let op_node = concrete.child_node(SyntaxKind::AssignOp)?;
            let op = match op_node.first_token()?.text() {
                "=" => AssignOp::Assign,
                "+=" => AssignOp::AddAssign,
                "-=" => AssignOp::SubAssign,
                "*=" => AssignOp::MulAssign,
                "/=" => AssignOp::DivAssign,
                "%=" => AssignOp::RemAssign,
                "&=" => AssignOp::AndAssign,
                "|=" => AssignOp::OrAssign,
                "^=" => AssignOp::XorAssign,
                "<<=" => AssignOp::ShlAssign,
                ">>=" => AssignOp::ShrAssign,
                ">>>=" => AssignOp::UshrAssign,
                _ => return None,
            };
            Some(Expr::Assign {
                op,
                lhs: Box::new(extract_expr(&lhs, ctx)?),
                rhs: Box::new(extract_expr(&rhs, ctx)?),
                line,
            })
        }
        SyntaxKind::TernaryExpr => {
            let exprs = concrete.children_nodes(SyntaxKind::Expr);
            if exprs.len() < 3 {
                return None;
            }
            Some(Expr::Ternary {
                cond: Box::new(extract_expr(&exprs[0], ctx)?),
                then_expr: Box::new(extract_expr(&exprs[1], ctx)?),
                else_expr: Box::new(extract_expr(&exprs[2], ctx)?),
                line,
            })
        }
        SyntaxKind::CastExpr => {
            let ty = concrete.child_node(SyntaxKind::TypeRef)?;
            let ty = type_from_ref(&ty, ctx);
            let expr = extract_expr(&concrete.child_node(SyntaxKind::Expr)?, ctx)?;
            Some(Expr::Cast {
                ty,
                expr: Box::new(expr),
                line,
            })
        }
        other => {
            ctx.error(
                concrete,
                format!("expression `{other:?}` is not supported by the built-in compiler"),
            );
            None
        }
    }
}

fn extract_array_init_elements(node: &SyntaxNode, ctx: &mut ExtractContext<'_>) -> Vec<Expr> {
    let mut elements = Vec::new();
    let Some(list) = node.child_node(SyntaxKind::ArrayInitList) else {
        return elements;
    };
    for element in list.children_nodes(SyntaxKind::ArrayInitElement) {
        let Some(inner) = element.first_child_node() else {
            continue;
        };
        if inner.kind() == SyntaxKind::ArrayInit {
            let line = ctx.lines.line(inner.range().start());
            elements.push(Expr::ArrayInit {
                elements: extract_array_init_elements(inner, ctx),
                line,
            });
        } else if let Some(expr) = extract_expr(inner, ctx) {
            elements.push(expr);
        }
    }
    elements
}

fn expr_has_assert(_expr: &Expr) -> bool {
    false
}

fn stmt_has_assert(statement: &Stmt) -> bool {
    match statement {
        Stmt::Block(block) => block.statements.iter().any(stmt_has_assert),
        Stmt::If {
            then_branch,
            else_branch,
            ..
        } => {
            stmt_has_assert(then_branch)
                || else_branch
                    .as_ref()
                    .is_some_and(|branch| stmt_has_assert(branch))
        }
        Stmt::While { body, .. }
        | Stmt::DoWhile { body, .. }
        | Stmt::For { body, .. }
        | Stmt::EnhancedFor { body, .. } => stmt_has_assert(body),
        Stmt::Try {
            body,
            catches,
            finally,
            ..
        } => {
            body.statements.iter().any(stmt_has_assert)
                || catches
                    .iter()
                    .any(|clause| clause.body.statements.iter().any(stmt_has_assert))
                || finally
                    .as_ref()
                    .is_some_and(|block| block.statements.iter().any(stmt_has_assert))
        }
        Stmt::Switch { cases, .. } => cases
            .iter()
            .any(|case| case.statements.iter().any(stmt_has_assert)),
        Stmt::Assert { .. } => true,
        _ => false,
    }
}

fn block_has_assert(block: &Block) -> bool {
    block.statements.iter().any(stmt_has_assert)
}

fn constant_value(expr: &Expr, ty: &JType) -> Option<ConstValue> {
    match ty {
        JType::Boolean => eval_int(expr).map(|value| ConstValue::Integer(i32::from(value != 0))),
        JType::Byte | JType::Short | JType::Char | JType::Int => {
            eval_int(expr).map(|value| ConstValue::Integer(value as i32))
        }
        JType::Long => eval_int(expr).map(ConstValue::Long),
        JType::Float => eval_float(expr).map(|value| ConstValue::Float(value.to_bits())),
        JType::Double => eval_double(expr).map(|value| ConstValue::Double(value.to_bits())),
        JType::Object(name) if name == "java/lang/String" => {
            eval_string(expr).map(ConstValue::String)
        }
        _ => None,
    }
}

fn eval_int(expr: &Expr) -> Option<i64> {
    match expr {
        Expr::IntLit(value, _) => Some(i64::from(*value)),
        Expr::LongLit(value, _) => Some(*value),
        Expr::CharLit(value, _) => Some(i64::from(*value)),
        Expr::BoolLit(value, _) => Some(i64::from(*value)),
        Expr::Unary { op, expr, .. } => {
            let value = eval_int(expr)?;
            Some(match op {
                UnaryOp::Plus => value,
                UnaryOp::Minus => value.wrapping_neg(),
                UnaryOp::BitNot => !value,
                UnaryOp::Not => i64::from(value == 0),
                _ => return None,
            })
        }
        Expr::Binary { op, lhs, rhs, .. } => {
            let left = eval_int(lhs)?;
            let right = eval_int(rhs)?;
            Some(match op {
                BinOp::Add => left.wrapping_add(right),
                BinOp::Sub => left.wrapping_sub(right),
                BinOp::Mul => left.wrapping_mul(right),
                BinOp::Div => left.checked_div(right)?,
                BinOp::Rem => left.checked_rem(right)?,
                BinOp::Shl => left.wrapping_shl(right as u32),
                BinOp::Shr => left.wrapping_shr(right as u32),
                BinOp::Ushr => ((left as u64).wrapping_shr(right as u32)) as i64,
                BinOp::And => left & right,
                BinOp::Or => left | right,
                BinOp::Xor => left ^ right,
                BinOp::Eq => i64::from(left == right),
                BinOp::Ne => i64::from(left != right),
                BinOp::Lt => i64::from(left < right),
                BinOp::Le => i64::from(left <= right),
                BinOp::Gt => i64::from(left > right),
                BinOp::Ge => i64::from(left >= right),
                BinOp::AndAnd => i64::from(left != 0 && right != 0),
                BinOp::OrOr => i64::from(left != 0 || right != 0),
            })
        }
        Expr::Cast { ty, expr, .. } => {
            let value = eval_int(expr)?;
            Some(match ty {
                JType::Byte => i64::from(value as i8),
                JType::Short => i64::from(value as i16),
                JType::Char => i64::from(value as u16),
                JType::Int => i64::from(value as i32),
                JType::Long => value,
                _ => return None,
            })
        }
        _ => None,
    }
}

fn eval_float(expr: &Expr) -> Option<f32> {
    match expr {
        Expr::FloatLit(bits, _) => Some(f32::from_bits(*bits)),
        Expr::IntLit(value, _) => Some(*value as f32),
        Expr::CharLit(value, _) => Some(f32::from(*value)),
        Expr::Unary {
            op: UnaryOp::Minus,
            expr,
            ..
        } => Some(-eval_float(expr)?),
        Expr::Unary {
            op: UnaryOp::Plus,
            expr,
            ..
        } => eval_float(expr),
        Expr::Binary { op, lhs, rhs, .. } => {
            let left = eval_float(lhs)?;
            let right = eval_float(rhs)?;
            Some(match op {
                BinOp::Add => left + right,
                BinOp::Sub => left - right,
                BinOp::Mul => left * right,
                BinOp::Div => left / right,
                BinOp::Rem => left % right,
                _ => return None,
            })
        }
        _ => None,
    }
}

fn eval_double(expr: &Expr) -> Option<f64> {
    match expr {
        Expr::DoubleLit(bits, _) => Some(f64::from_bits(*bits)),
        Expr::FloatLit(bits, _) => Some(f64::from(f32::from_bits(*bits))),
        Expr::IntLit(value, _) => Some(f64::from(*value)),
        Expr::LongLit(value, _) => Some(*value as f64),
        Expr::CharLit(value, _) => Some(f64::from(*value)),
        Expr::Unary {
            op: UnaryOp::Minus,
            expr,
            ..
        } => Some(-eval_double(expr)?),
        Expr::Unary {
            op: UnaryOp::Plus,
            expr,
            ..
        } => eval_double(expr),
        Expr::Binary { op, lhs, rhs, .. } => {
            let left = eval_double(lhs)?;
            let right = eval_double(rhs)?;
            Some(match op {
                BinOp::Add => left + right,
                BinOp::Sub => left - right,
                BinOp::Mul => left * right,
                BinOp::Div => left / right,
                BinOp::Rem => left % right,
                _ => return None,
            })
        }
        _ => None,
    }
}

fn eval_string(expr: &Expr) -> Option<String> {
    match expr {
        Expr::StringLit(value, _) => Some(value.clone()),
        Expr::Binary {
            op: BinOp::Add,
            lhs,
            rhs,
            ..
        } => {
            let mut left = eval_string(lhs)?;
            let right = eval_string(rhs)?;
            left.push_str(&right);
            Some(left)
        }
        _ => None,
    }
}

pub(crate) fn non_trivia_text(node: &SyntaxNode) -> String {
    let mut text = String::new();
    for token in node.descendant_tokens() {
        if !token.kind().is_trivia() {
            text.push_str(token.text());
        }
    }
    text
}

fn parse_int(text: &str) -> Option<i64> {
    let cleaned: String = text.chars().filter(|&ch| ch != '_').collect();
    let (digits, radix) = if let Some(rest) = cleaned
        .strip_prefix("0x")
        .or_else(|| cleaned.strip_prefix("0X"))
    {
        (rest, 16)
    } else if let Some(rest) = cleaned
        .strip_prefix("0b")
        .or_else(|| cleaned.strip_prefix("0B"))
    {
        (rest, 2)
    } else if cleaned.starts_with('0')
        && cleaned.len() > 1
        && cleaned.chars().all(|ch| ch.is_ascii_digit())
    {
        (&cleaned[1..], 8)
    } else {
        (cleaned.as_str(), 10)
    };
    let digits = digits.trim_end_matches(['l', 'L']);
    if let Ok(value) = i64::from_str_radix(digits, radix) {
        return Some(value);
    }
    // Unsigned 32/64-bit literals such as 0xFFFFFFFF.
    if radix == 16 && digits.len() == 16 {
        return u64::from_str_radix(digits, 16)
            .ok()
            .map(|value| value as i64);
    }
    u32::from_str_radix(digits, radix)
        .ok()
        .map(|value| i64::from(value as i32))
}

fn parse_float(text: &str) -> Option<f32> {
    let cleaned: String = text
        .chars()
        .filter(|&ch| ch != '_')
        .collect::<String>()
        .trim_end_matches(['f', 'F'])
        .to_string();
    cleaned.parse::<f32>().ok()
}

fn parse_double(text: &str) -> Option<f64> {
    let cleaned: String = text
        .chars()
        .filter(|&ch| ch != '_')
        .collect::<String>()
        .trim_end_matches(['d', 'D'])
        .to_string();
    cleaned.parse::<f64>().ok()
}

fn parse_char(text: &str) -> Option<u32> {
    let inner = text.strip_prefix('\'')?.strip_suffix('\'')?;
    parse_escaped_char_seq(inner)
        .and_then(|mut chars| chars.pop())
        .map(|ch| ch as u32)
}

fn parse_string(text: &str) -> Option<String> {
    let raw = if text.starts_with("\"\"\"") {
        text.strip_prefix("\"\"\"")?.strip_suffix("\"\"\"")?
    } else {
        text.strip_prefix('"')?.strip_suffix('"')?
    };
    let chars = parse_escaped_char_seq(raw)?;
    Some(chars.into_iter().collect())
}

fn parse_escaped_char_seq(raw: &str) -> Option<Vec<char>> {
    let mut chars = Vec::new();
    let mut iter = raw.chars();
    while let Some(ch) = iter.next() {
        if ch != '\\' {
            chars.push(ch);
            continue;
        }
        let escape = iter.next()?;
        match escape {
            'n' => chars.push('\n'),
            'r' => chars.push('\r'),
            't' => chars.push('\t'),
            'b' => chars.push('\u{08}'),
            'f' => chars.push('\u{0c}'),
            '"' => chars.push('"'),
            '\'' => chars.push('\''),
            '\\' => chars.push('\\'),
            's' => chars.push(' '),
            'u' => {
                let mut hex = String::new();
                for _ in 0..4 {
                    hex.push(iter.next()?);
                }
                let value = u32::from_str_radix(&hex, 16).ok()?;
                chars.push(char::from_u32(value)?);
            }
            digit @ '0'..='7' => {
                let mut value = digit.to_digit(8)?;
                for _ in 0..2 {
                    if let Some(next) = iter.clone().next()
                        && let Some(digit) = next.to_digit(8)
                    {
                        iter.next();
                        value = value * 8 + digit;
                    }
                }
                chars.push(char::from_u32(value)?);
            }
            other => chars.push(other),
        }
    }
    Some(chars)
}

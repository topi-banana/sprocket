use alloc::boxed::Box;
use alloc::collections::BTreeMap;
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
pub(crate) const ACC_STRICT: u16 = 0x0800;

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
pub(crate) struct FieldDecl {
    pub name: String,
    pub ty: JType,
    pub flags: u16,
    pub constant: Option<ConstValue>,
}

#[derive(Debug, Clone)]
pub(crate) struct Param {
    pub name: String,
    pub ty: JType,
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
    Break {
        line: u32,
    },
    Continue {
        line: u32,
    },
    Empty,
}

#[derive(Debug, Clone)]
pub(crate) struct LocalDeclaration {
    pub name: String,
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
        type_name: String,
        args: Vec<Expr>,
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
            | Self::Field { line, .. }
            | Self::Call { line, .. }
            | Self::New { line, .. }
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
}

impl TypeResolver {
    pub(crate) fn new() -> Self {
        Self {
            package: String::new(),
            imports: BTreeMap::new(),
            wildcard_imports: Vec::new(),
            declared: BTreeMap::new(),
        }
    }

    pub(crate) fn resolve_name(&self, name: &str) -> String {
        if name.contains('.') {
            return name.replace('.', "/");
        }
        if let Some(imported) = self.imports.get(name) {
            return imported.replace('.', "/");
        }
        if matches!(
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
                | "Void"
        ) {
            return format!("java/lang/{name}");
        }
        if let Some(internal) = self.declared.get(name) {
            return internal.clone();
        }
        if !self.package.is_empty() {
            let candidate = format!("{}/{}", self.package.replace('.', "/"), name);
            if self.declared.values().any(|value| value == &candidate) {
                return candidate;
            }
        }
        name.to_string()
    }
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
    for node in root.descendants() {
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
                | SyntaxKind::EnumDecl
                | SyntaxKind::RecordDecl
        ) {
            continue;
        }
        if let Some(name) = concrete.child_token(SyntaxKind::Ident) {
            let simple = name.text().to_string();
            let internal = format!("{prefix}{simple}");
            declared.insert(simple, internal);
        }
    }
}

pub(crate) fn extract_compilation_unit(
    root: &SyntaxNode,
    source_name: &str,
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
        if concrete.kind() != SyntaxKind::ClassDecl {
            errors.push(ModelError {
                file: source_name.to_string(),
                line: lines.line(concrete.range().start()),
                column: 1,
                message: format!(
                    "unsupported type declaration `{:?}` (only classes are supported)",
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
        };
        if let Some(class) = extract_class(concrete, &package_name, &source_file, &mut ctx) {
            classes.push(class);
        }
    }
    classes
}

fn extract_class(
    node: &SyntaxNode,
    package: &str,
    source_file: &str,
    ctx: &mut ExtractContext<'_>,
) -> Option<ClassDecl> {
    let mut flags = parse_modifiers(node);
    let name = node
        .child_token(SyntaxKind::Ident)
        .map(|token| token.text().to_string())?;
    let prefix = if package.is_empty() {
        String::new()
    } else {
        format!("{}/", package.replace('.', "/"))
    };
    let internal_name = format!("{prefix}{name}");
    let super_name = node
        .child_node(SyntaxKind::ExtendsClause)
        .and_then(|clause| clause.child_node(SyntaxKind::TypeRef))
        .map_or_else(
            || "java/lang/Object".to_string(),
            |ty| match type_from_ref(&ty, ctx) {
                JType::Object(name) => name,
                _ => "java/lang/Object".to_string(),
            },
        );
    let mut interfaces = Vec::new();
    if let Some(clause) = node.child_node(SyntaxKind::ImplementsClause) {
        if let Some(list) = clause.child_node(SyntaxKind::TypeList) {
            for ty in list.children_nodes(SyntaxKind::TypeRef) {
                if let JType::Object(name) = type_from_ref(&ty, ctx) {
                    interfaces.push(name);
                }
            }
        }
    }
    flags |= ACC_SUPER;
    let line = ctx.lines.line(node.range().start());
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
                ctx.error(member_node, "nested type declarations are not supported");
            }
            SyntaxKind::EmptyDecl => {}
            _ => {}
        }
    }
    if !has_explicit_constructor {
        let visibility = flags & (ACC_PUBLIC | ACC_PRIVATE | ACC_PROTECTED);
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
            },
        );
    }
    Some(ClassDecl {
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
    })
}

fn extract_field(
    node: &SyntaxNode,
    fields: &mut Vec<FieldDecl>,
    static_init: &mut Vec<InitItem>,
    instance_init: &mut Vec<InitItem>,
    ctx: &mut ExtractContext<'_>,
) {
    let flags = parse_modifiers(node);
    let ty = node
        .child_node(SyntaxKind::TypeRef)
        .map_or(JType::Object("java/lang/Object".into()), |ty| {
            type_from_ref(&ty, ctx)
        });
    let Some(decls) = node.child_node(SyntaxKind::VarDeclList) else {
        return;
    };
    for declarator in decls.children_nodes(SyntaxKind::VarDeclarator) {
        let Some(name_token) = declarator.child_token(SyntaxKind::Ident) else {
            continue;
        };
        let name = name_token.text().to_string();
        let line = ctx.lines.line(declarator.range().start());
        let init = declarator
            .child_node(SyntaxKind::Expr)
            .and_then(|expr| extract_expr(&expr, ctx));
        let is_static_final = flags & ACC_STATIC != 0 && flags & ACC_FINAL != 0;
        let mut constant = None;
        if is_static_final {
            if let Some(expr) = &init {
                constant = constant_value(expr, &ty);
            }
        }
        fields.push(FieldDecl {
            name,
            ty: ty.clone(),
            flags,
            constant,
        });
        if let Some(expr) = init {
            let is_constant = fields.last().is_some_and(|field| field.constant.is_some());
            if !is_constant {
                let item = InitItem::Field {
                    name: fields
                        .last()
                        .map_or_else(String::new, |field| field.name.clone()),
                    ty: ty.clone(),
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

fn extract_method(node: &SyntaxNode, ctx: &mut ExtractContext<'_>) -> Option<MethodDecl> {
    let flags = parse_modifiers(node);
    let name = node
        .child_token(SyntaxKind::Ident)
        .map(|token| token.text().to_string())?;
    let return_ty = node
        .child_node(SyntaxKind::TypeRef)
        .map_or(JType::Void, |ty| type_from_ref(&ty, ctx));
    let params = extract_params(node, ctx);
    let descriptor = make_descriptor(&params, &return_ty);
    let body_node = node.child_node(SyntaxKind::Block);
    let body = body_node
        .as_ref()
        .and_then(|block| extract_block(block, ctx));
    let line = ctx.lines.line(node.range().start());
    let closing_line = body_node.as_ref().map_or(line, |block| {
        block
            .child_token(SyntaxKind::RBrace)
            .map_or(line, |token| ctx.lines.line(token.range().start()))
    });
    Some(MethodDecl {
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
    })
}

fn extract_constructor(node: &SyntaxNode, ctx: &mut ExtractContext<'_>) -> Option<MethodDecl> {
    let flags = parse_modifiers(node);
    let params = extract_params(node, ctx);
    let descriptor = make_descriptor(&params, &JType::Void);
    let body_node = node.child_node(SyntaxKind::Block);
    let body = body_node
        .as_ref()
        .and_then(|block| extract_block(block, ctx));
    let line = ctx.lines.line(node.range().start());
    let closing_line = body_node.as_ref().map_or(line, |block| {
        block
            .child_token(SyntaxKind::RBrace)
            .map_or(line, |token| ctx.lines.line(token.range().start()))
    });
    Some(MethodDecl {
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
    })
}

fn extract_params(node: &SyntaxNode, ctx: &mut ExtractContext<'_>) -> Vec<Param> {
    let mut params = Vec::new();
    let Some(list) = node.child_node(SyntaxKind::ParamList) else {
        return params;
    };
    for param in list.children_nodes(SyntaxKind::Param) {
        let name = param
            .child_token(SyntaxKind::Ident)
            .map_or_else(String::new, |token| token.text().to_string());
        let mut ty = param
            .child_node(SyntaxKind::TypeRef)
            .map_or(JType::Object("java/lang/Object".into()), |ty| {
                type_from_ref(&ty, ctx)
            });
        if param.child_token(SyntaxKind::Ellipsis).is_some() {
            ty = JType::Array(Box::new(ty));
        }
        params.push(Param { name, ty });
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
            SyntaxKind::KwStrictfp => ACC_STRICT,
            _ => 0,
        };
    }
    flags
}

fn type_from_ref(node: &SyntaxNode, ctx: &mut ExtractContext<'_>) -> JType {
    let concrete = if node.kind() == SyntaxKind::TypeRef {
        node.first_child_node().unwrap_or(node)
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
            if name == "var" {
                ctx.error(
                    concrete,
                    "`var` is not supported in field or parameter types",
                );
                return JType::Object("java/lang/Object".into());
            }
            let internal = ctx.resolver.resolve_name(&name);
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
        SyntaxKind::EmptyStmt => Some(Stmt::Empty),
        SyntaxKind::EnhancedForStmt => {
            ctx.error(
                concrete,
                "enhanced for loops are not supported by the built-in compiler",
            );
            None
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
            let name = concrete.child_token(SyntaxKind::Ident).or_else(|| {
                concrete
                    .child_node(SyntaxKind::NameExpr)
                    .and_then(|node| node.child_token(SyntaxKind::Ident))
            })?;
            Some(Expr::Field {
                receiver: Box::new(receiver),
                name: name.text().to_string(),
                line,
            })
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

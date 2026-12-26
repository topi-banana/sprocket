use super::*;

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
    SuperQualifier(Box<Expr>, u32),
    Field {
        receiver: Box<Expr>,
        name: String,
        type_args: Vec<JType>,
        site_id: u32,
        line: u32,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
        site_id: u32,
        line: u32,
    },
    New {
        receiver: Option<Box<Expr>>,
        type_name: String,
        type_sig: Option<String>,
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
        extra_bounds: Vec<JType>,
        expr: Box<Expr>,
        line: u32,
    },
}
impl Expr {
    pub(crate) fn line_mut(&mut self) -> &mut u32 {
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
            | Self::SuperQualifier(_, line)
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
            | Self::Cast { line, .. } => line,
        }
    }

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
            | Self::SuperQualifier(_, line)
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

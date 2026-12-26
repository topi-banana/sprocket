use super::*;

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
    pub line: u32,
    pub closing_line: u32,
}
#[derive(Debug, Clone)]
pub(crate) enum Stmt {
    Block(Block),
    LocalVar {
        ty: JType,
        gtype_sig: Option<String>,
        declarations: Vec<LocalDeclaration>,
        line: u32,
        flags: u16,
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
        gtype_sig: Option<String>,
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
    Empty(u32),
}
#[derive(Debug, Clone)]
pub(crate) struct SwitchCaseDecl {
    pub labels: Vec<Option<Expr>>,
    pub statements: Vec<Stmt>,
    pub is_arrow: bool,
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
    pub types: Vec<JType>,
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

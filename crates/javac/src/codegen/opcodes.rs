use super::*;

pub(crate) fn numeric_promote(left: &JType, right: &JType) -> JType {
    if *left == JType::Double || *right == JType::Double {
        JType::Double
    } else if *left == JType::Float || *right == JType::Float {
        JType::Float
    } else if *left == JType::Long || *right == JType::Long {
        JType::Long
    } else {
        JType::Int
    }
}

pub(crate) fn binary_opcode(op: BinOp, ty: &JType) -> u8 {
    let base = match ty {
        JType::Long => 1,
        JType::Float => 2,
        JType::Double => 3,
        _ => 0,
    };
    // iadd=0x60, ladd=0x61, fadd=0x62, dadd=0x63; sub=0x64...
    0x60 + base
        + match op {
            BinOp::Add => 0x00,
            BinOp::Sub => 0x04,
            BinOp::Mul => 0x08,
            BinOp::Div => 0x0c,
            BinOp::Rem => 0x10,
            BinOp::And => 0x1e,
            BinOp::Or => 0x20,
            BinOp::Xor => 0x22,
            BinOp::Shl => 0x18,
            BinOp::Shr => 0x1a,
            BinOp::Ushr => 0x1c,
            _ => 0x00,
        }
}

pub(crate) fn assign_to_binop(op: AssignOp) -> BinOp {
    match op {
        AssignOp::AddAssign => BinOp::Add,
        AssignOp::SubAssign => BinOp::Sub,
        AssignOp::MulAssign => BinOp::Mul,
        AssignOp::DivAssign => BinOp::Div,
        AssignOp::RemAssign => BinOp::Rem,
        AssignOp::AndAssign => BinOp::And,
        AssignOp::OrAssign => BinOp::Or,
        AssignOp::XorAssign => BinOp::Xor,
        AssignOp::ShlAssign => BinOp::Shl,
        AssignOp::ShrAssign => BinOp::Shr,
        AssignOp::UshrAssign => BinOp::Ushr,
        AssignOp::Assign => BinOp::Add,
    }
}

pub(crate) fn single_branch_opcode(op: BinOp, jump_on_true: bool) -> u8 {
    match (op, jump_on_true) {
        (BinOp::Eq, true) | (BinOp::Ne, false) => 0x99, // ifeq
        (BinOp::Ne, true) | (BinOp::Eq, false) => 0x9a, // ifne
        (BinOp::Lt, true) | (BinOp::Ge, false) => 0x9b, // iflt
        (BinOp::Ge, true) | (BinOp::Lt, false) => 0x9c, // ifge
        (BinOp::Gt, true) | (BinOp::Le, false) => 0x9d, // ifgt
        (BinOp::Le, true) | (BinOp::Gt, false) => 0x9e, // less-or-equal branch
        _ => 0x99,
    }
}

pub(crate) fn swap_comparison(op: BinOp) -> BinOp {
    match op {
        BinOp::Lt => BinOp::Gt,
        BinOp::Le => BinOp::Ge,
        BinOp::Gt => BinOp::Lt,
        BinOp::Ge => BinOp::Le,
        other => other,
    }
}

pub(crate) fn return_opcode(ty: &JType) -> u8 {
    if ty.is_int_like() || *ty == JType::Boolean {
        0xac
    } else if *ty == JType::Long {
        0xad
    } else if *ty == JType::Float {
        0xae
    } else if *ty == JType::Double {
        0xaf
    } else if *ty == JType::Void {
        0xb1
    } else {
        0xb0
    }
}

pub(crate) fn array_load_opcode(element: &JType) -> u8 {
    match element {
        JType::Boolean | JType::Byte => 0x33,
        JType::Char => 0x34,
        JType::Short => 0x35,
        JType::Int => 0x2e,
        JType::Long => 0x2f,
        JType::Float => 0x30,
        JType::Double => 0x31,
        _ => 0x32,
    }
}

pub(crate) fn array_store_opcode(element: &JType) -> u8 {
    match element {
        JType::Boolean | JType::Byte => 0x54,
        JType::Char => 0x55,
        JType::Short => 0x56,
        JType::Int => 0x4f,
        JType::Long => 0x50,
        JType::Float => 0x51,
        JType::Double => 0x52,
        _ => 0x53,
    }
}

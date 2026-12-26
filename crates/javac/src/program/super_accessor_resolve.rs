use super::*;

pub(crate) enum SiteResolved {
    One {
        member_owner: String,
        member_name: String,
        member_desc: String,
        member_ty: JType,
        member_static: bool,
        kind: AccessorKind,
        acode: u8,
        extra_params: Vec<JType>,
    },
    BoxedPostop {
        member_owner: String,
        member_name: String,
        member_desc: String,
        member_ty: JType,
        member_static: bool,
        op: UnaryOp,
    },
}

pub(crate) fn resolve_super_site(
    program: &Program,
    site: &SuperAccessSite,
    lookup: &str,
) -> Option<SiteResolved> {
    let resolve_field = |this: &Program| -> Option<FieldInfo> {
        this.resolve_field(lookup, &site.name).or_else(|| {
            crate::jdk_lookup::find_field_in_hierarchy(lookup, &site.name).map(|sig| {
                let mut flags = 0u16;
                if sig.is_static {
                    flags |= ACC_STATIC;
                }
                FieldInfo {
                    owner: sig.owner.to_string(),
                    name: sig.name.to_string(),
                    ty: jtype_from_descriptor(sig.desc),
                    flags,
                    constant: None,
                }
            })
        })
    };
    let resolved = match site.kind.clone() {
        SuperSiteKind::FieldGet => {
            let field = resolve_field(program)?;
            SiteResolved::One {
                member_owner: field.owner,
                member_name: field.name,
                member_desc: field.ty.descriptor(),
                member_ty: field.ty,
                member_static: field.flags & ACC_STATIC != 0,
                kind: AccessorKind::FieldGet,
                acode: 1,
                extra_params: Vec::new(),
            }
        }
        SuperSiteKind::FieldSet => {
            let field = resolve_field(program)?;
            let ty = field.ty.clone();
            SiteResolved::One {
                member_owner: field.owner,
                member_name: field.name,
                member_desc: field.ty.descriptor(),
                member_ty: field.ty,
                member_static: field.flags & ACC_STATIC != 0,
                kind: AccessorKind::FieldAssign,
                acode: 3,
                extra_params: alloc::vec![ty],
            }
        }
        SuperSiteKind::FieldBinary(op) => {
            let field = resolve_field(program)?;
            let acode = access_assign_code(field.ty.clone(), op)?;
            let rhs_ty = if matches!(
                op,
                AssignOp::ShlAssign | AssignOp::ShrAssign | AssignOp::UshrAssign
            ) || field.ty.is_int_like()
            {
                JType::Int
            } else {
                field.ty.clone()
            };
            SiteResolved::One {
                member_owner: field.owner,
                member_name: field.name,
                member_desc: field.ty.descriptor(),
                member_ty: field.ty,
                member_static: field.flags & ACC_STATIC != 0,
                kind: AccessorKind::FieldBinary(op),
                acode,
                extra_params: alloc::vec![rhs_ty],
            }
        }
        SuperSiteKind::FieldUnary { op } => {
            let field = resolve_field(program)?;
            let is_post = matches!(op, UnaryOp::PostInc | UnaryOp::PostDec);
            if is_post && field.ty.is_reference() {
                SiteResolved::BoxedPostop {
                    member_owner: field.owner,
                    member_name: field.name,
                    member_desc: field.ty.descriptor(),
                    member_ty: field.ty,
                    member_static: field.flags & ACC_STATIC != 0,
                    op,
                }
            } else {
                let acode = match op {
                    UnaryOp::PreInc => 5,
                    UnaryOp::PreDec => 7,
                    UnaryOp::PostInc => 9,
                    UnaryOp::PostDec => 11,
                    _ => return None,
                };
                SiteResolved::One {
                    member_owner: field.owner,
                    member_name: field.name,
                    member_desc: field.ty.descriptor(),
                    member_ty: field.ty,
                    member_static: field.flags & ACC_STATIC != 0,
                    kind: AccessorKind::FieldIncDec(op),
                    acode,
                    extra_params: Vec::new(),
                }
            }
        }
        SuperSiteKind::MethodCall { arg_count } => {
            let (owner, desc, params, return_ty, is_static) =
                program.accessor_method_info(lookup, &site.name, arg_count)?;
            SiteResolved::One {
                member_owner: owner,
                member_name: site.name.clone(),
                member_desc: desc,
                member_ty: return_ty,
                member_static: is_static,
                kind: AccessorKind::MethodCall,
                acode: 1,
                extra_params: params,
            }
        }
    };
    Some(resolved)
}

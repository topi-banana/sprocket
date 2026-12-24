use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::model::{ClassDecl, ConstValue, JType, MethodDecl};

#[derive(Debug, Clone)]
pub(crate) struct FieldInfo {
    pub owner: String,
    pub name: String,
    pub ty: JType,
    pub flags: u16,
    pub constant: Option<ConstValue>,
}

#[derive(Debug, Clone)]
pub(crate) struct MethodInfo {
    pub owner: String,
    pub name: String,
    pub descriptor: String,
    pub flags: u16,
    pub return_ty: JType,
    pub params: Vec<JType>,
    #[allow(dead_code)]
    pub is_constructor: bool,
}

pub(crate) struct Program {
    pub classes: Vec<ClassDecl>,
    pub index: BTreeMap<String, usize>,
}

impl Program {
    pub(crate) fn new(classes: Vec<ClassDecl>) -> Self {
        let mut index = BTreeMap::new();
        for (position, class) in classes.iter().enumerate() {
            index.insert(class.internal_name.clone(), position);
            index.entry(class.name.clone()).or_insert(position);
        }
        Self { classes, index }
    }

    pub(crate) fn class_by_internal(&self, name: &str) -> Option<&ClassDecl> {
        self.index
            .get(name)
            .map(|&position| &self.classes[position])
    }

    pub(crate) fn class_by_name(&self, name: &str) -> Option<&ClassDecl> {
        if let Some(class) = self.class_by_internal(name) {
            return Some(class);
        }
        self.classes.iter().find(|class| class.name == name)
    }

    pub(crate) fn resolve_field(&self, class_name: &str, field_name: &str) -> Option<FieldInfo> {
        let mut current = Some(class_name.to_string());
        let mut guard = 0;
        while let Some(name) = current {
            guard += 1;
            if guard > 32 {
                break;
            }
            let class = self.class_by_internal(&name)?;
            if let Some(field) = class.fields.iter().find(|field| field.name == field_name) {
                return Some(FieldInfo {
                    owner: class.internal_name.clone(),
                    name: field.name.clone(),
                    ty: field.ty.clone(),
                    flags: field.flags,
                    constant: field.constant.clone(),
                });
            }
            current = Some(class.super_name.clone());
        }
        None
    }

    pub(crate) fn resolve_method(
        &self,
        class_name: &str,
        method_name: &str,
        args: &[JType],
    ) -> Option<MethodInfo> {
        let mut current = Some(class_name.to_string());
        let mut guard = 0;
        while let Some(name) = current {
            guard += 1;
            if guard > 32 {
                break;
            }
            let Some(class) = self.class_by_internal(&name) else {
                break;
            };
            if let Some(info) = pick_overload(&class.internal_name, class, method_name, args, false)
            {
                return Some(info);
            }
            current = Some(class.super_name.clone());
        }
        None
    }

    pub(crate) fn resolve_constructor(
        &self,
        class_name: &str,
        args: &[JType],
    ) -> Option<MethodInfo> {
        let class = self.class_by_internal(class_name)?;
        pick_overload(&class.internal_name, class, "<init>", args, true)
    }
}

fn pick_overload(
    owner: &str,
    class: &ClassDecl,
    method_name: &str,
    args: &[JType],
    constructor: bool,
) -> Option<MethodInfo> {
    let candidates: Vec<&MethodDecl> = class
        .methods
        .iter()
        .filter(|method| {
            if constructor {
                method.is_constructor
            } else {
                !method.is_constructor && method.name == method_name
            }
        })
        .filter(|method| method.params.len() == args.len())
        .collect();
    if candidates.is_empty() {
        return None;
    }
    // Prefer an exact descriptor match.
    let program_like_assign = |from: &JType, to: &JType| simple_assignable(from, to);
    let exact = candidates.iter().find(|method| {
        method
            .params
            .iter()
            .zip(args)
            .all(|(param, arg)| &param.ty == arg)
    });
    let widening = candidates.iter().find(|method| {
        method
            .params
            .iter()
            .zip(args)
            .all(|(param, arg)| program_like_assign(arg, &param.ty))
    });
    let selected = exact.or(widening).or_else(|| candidates.first())?;
    Some(MethodInfo {
        owner: owner.to_string(),
        name: selected.name.clone(),
        descriptor: selected.descriptor.clone(),
        flags: selected.flags,
        return_ty: selected.return_ty.clone(),
        params: selected
            .params
            .iter()
            .map(|param| param.ty.clone())
            .collect(),
        is_constructor: selected.is_constructor,
    })
}

fn simple_assignable(from: &JType, to: &JType) -> bool {
    if from == to {
        return true;
    }
    if matches!(from, JType::Null) && to.is_reference() {
        return true;
    }
    match (from, to) {
        (JType::Byte, JType::Short | JType::Int | JType::Long | JType::Float | JType::Double)
        | (JType::Short, JType::Int | JType::Long | JType::Float | JType::Double)
        | (JType::Char, JType::Int | JType::Long | JType::Float | JType::Double)
        | (JType::Int, JType::Long | JType::Float | JType::Double)
        | (JType::Long, JType::Float | JType::Double)
        | (JType::Float, JType::Double) => true,
        (JType::Object(_), JType::Object(name)) => name == "java/lang/Object",
        (JType::Array(_), JType::Object(name)) => {
            name == "java/lang/Object"
                || name == "java/lang/Cloneable"
                || name == "java/io/Serializable"
        }
        (JType::Array(a), JType::Array(b)) => simple_assignable(a, b),
        _ => false,
    }
}

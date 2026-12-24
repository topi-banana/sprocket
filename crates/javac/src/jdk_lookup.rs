use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub(crate) use crate::jdk_table::MethodSig;
use crate::jdk_table::{CLASSES, ClassInfo, FIELDS, FieldSig, METHODS};

#[allow(dead_code)]
pub(crate) fn find_method_exact(
    owner: &str,
    name: &str,
    params: &str,
) -> Option<&'static MethodSig> {
    let mut low = 0usize;
    let mut high = METHODS.len();
    while low < high {
        let mid = (low + high) / 2;
        let entry = &METHODS[mid];
        let key = (entry.owner, entry.name, entry.params);
        let target = (owner, name, params);
        match key.cmp(&target) {
            core::cmp::Ordering::Less => low = mid + 1,
            core::cmp::Ordering::Greater => high = mid,
            core::cmp::Ordering::Equal => {
                // Return the first entry for this key (ignore return covariance).
                let mut index = mid;
                while index > 0 {
                    let prev = &METHODS[index - 1];
                    if (prev.owner, prev.name, prev.params) == target {
                        index -= 1;
                    } else {
                        break;
                    }
                }
                return Some(&METHODS[index]);
            }
        }
    }
    None
}

fn method_start(owner: &str, name: &str) -> usize {
    let mut low = 0usize;
    let mut high = METHODS.len();
    while low < high {
        let mid = (low + high) / 2;
        let entry = &METHODS[mid];
        let key = (entry.owner, entry.name);
        let target = (owner, name);
        if key < target {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    low
}

pub(crate) fn methods_named(owner: &str, name: &str) -> core::slice::Iter<'static, MethodSig> {
    let start = method_start(owner, name);
    let mut end = start;
    while end < METHODS.len() && METHODS[end].owner == owner && METHODS[end].name == name {
        end += 1;
    }
    METHODS[start..end].iter()
}

pub(crate) fn methods_of(owner: &str) -> core::slice::Iter<'static, MethodSig> {
    let mut low = 0usize;
    let mut high = METHODS.len();
    while low < high {
        let mid = (low + high) / 2;
        let entry = &METHODS[mid];
        if entry.owner < owner {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    let start = low;
    let mut end = start;
    while end < METHODS.len() && METHODS[end].owner == owner {
        end += 1;
    }
    METHODS[start..end].iter()
}

pub(crate) fn find_field(owner: &str, name: &str) -> Option<&'static FieldSig> {
    let mut low = 0usize;
    let mut high = FIELDS.len();
    while low < high {
        let mid = (low + high) / 2;
        let entry = &FIELDS[mid];
        let key = (entry.owner, entry.name);
        let target = (owner, name);
        match key.cmp(&target) {
            core::cmp::Ordering::Less => low = mid + 1,
            core::cmp::Ordering::Greater => high = mid,
            core::cmp::Ordering::Equal => return Some(&FIELDS[mid]),
        }
    }
    None
}

pub(crate) fn class_info(internal: &str) -> Option<&'static ClassInfo> {
    CLASSES.iter().find(|entry| entry.internal == internal)
}

pub(crate) fn is_interface(internal: &str) -> bool {
    class_info(internal).is_some_and(|entry| entry.is_interface)
}

pub(crate) fn find_field_in_hierarchy(owner: &str, name: &str) -> Option<&'static FieldSig> {
    let mut visited = Vec::new();
    let mut stack = Vec::new();
    stack.push(owner.to_string());
    while let Some(current) = stack.pop() {
        if visited.iter().any(|entry: &String| entry == &current) {
            continue;
        }
        visited.push(current.clone());
        if let Some(field) = find_field(&current, name) {
            return Some(field);
        }
        if let Some(info) = class_info(&current) {
            if !info.super_name.is_empty() {
                stack.push(info.super_name.to_string());
            }
            for interface in info.interfaces {
                stack.push((*interface).to_string());
            }
        }
    }
    None
}

#[allow(dead_code)]
pub(crate) fn class_supertypes(owner: &str) -> Vec<&'static str> {
    let mut result = Vec::new();
    let mut visited: Vec<&'static str> = Vec::new();
    let mut stack: Vec<&'static str> = Vec::new();
    if let Some(info) = class_info(owner) {
        stack.push(info.super_name);
        stack.extend(info.interfaces.iter().copied());
    }
    while let Some(current) = stack.pop() {
        if current.is_empty() || visited.contains(&current) {
            continue;
        }
        visited.push(current);
        result.push(current);
        if let Some(info) = class_info(current) {
            if !info.super_name.is_empty() {
                stack.push(info.super_name);
            }
            stack.extend(info.interfaces.iter().copied());
        }
    }
    result
}

#[allow(dead_code)]
pub(crate) fn is_subtype_name(sub: &str, sup: &str) -> bool {
    if sub == sup {
        return true;
    }
    if sup == "java/lang/Object" {
        return true;
    }
    class_supertypes(sub).contains(&sup)
}

fn class_candidates(simple: &str) -> Vec<&'static ClassInfo> {
    let mut low = 0usize;
    let mut high = CLASSES.len();
    while low < high {
        let mid = (low + high) / 2;
        if CLASSES[mid].simple < simple {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    let mut result = Vec::new();
    let mut index = low;
    while index < CLASSES.len() && CLASSES[index].simple == simple {
        result.push(&CLASSES[index]);
        index += 1;
    }
    result
}

pub(crate) fn class_exists(internal: &str) -> bool {
    CLASSES.iter().any(|entry| entry.internal == internal)
}

pub(crate) fn resolve_simple_class(simple: &str, wildcard_imports: &[String]) -> Option<String> {
    let candidates = class_candidates(simple);
    if candidates.is_empty() {
        return None;
    }
    for prefix in wildcard_imports {
        let slash = prefix.replace('.', "/");
        if let Some(candidate) = candidates
            .iter()
            .find(|candidate| candidate.package == slash)
        {
            return Some(candidate.internal.to_string());
        }
    }
    if let Some(candidate) = candidates
        .iter()
        .find(|candidate| candidate.package == "java/lang")
    {
        return Some(candidate.internal.to_string());
    }
    None
}

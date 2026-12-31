use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub use crate::table::MethodSig;
use crate::table::{CLASSES_PARTS, ClassInfo, FIELDS_PARTS, FieldSig, METHODS_PARTS};

fn find_owner_part<T>(
    parts: &[&'static [T]],
    owner: &str,
    get_owner: impl Fn(&T) -> &'static str,
) -> Option<&'static [T]> {
    let mut low = 0usize;
    let mut high = parts.len();
    while low < high {
        let mid = (low + high) / 2;
        let part = parts[mid];
        if get_owner(&part[0]) <= owner {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    if low == 0 {
        return None;
    }
    let part = parts[low - 1];
    if get_owner(&part[part.len() - 1]) < owner {
        return None;
    }
    Some(part)
}

#[allow(dead_code)]
pub fn find_method_exact(owner: &str, name: &str, params: &str) -> Option<&'static MethodSig> {
    let part = find_owner_part(METHODS_PARTS, owner, |entry| entry.owner)?;
    let target = (owner, name, params);
    let mut low = 0usize;
    let mut high = part.len();
    while low < high {
        let mid = (low + high) / 2;
        let entry = &part[mid];
        let key = (entry.owner, entry.name, entry.params);
        match key.cmp(&target) {
            core::cmp::Ordering::Less => low = mid + 1,
            core::cmp::Ordering::Greater => high = mid,
            core::cmp::Ordering::Equal => {
                // Return the first entry for this key (ignore return covariance).
                let mut index = mid;
                while index > 0 {
                    let prev = &part[index - 1];
                    if (prev.owner, prev.name, prev.params) == target {
                        index -= 1;
                    } else {
                        break;
                    }
                }
                return Some(&part[index]);
            }
        }
    }
    None
}

fn method_start_in(part: &'static [MethodSig], owner: &str, name: &str) -> usize {
    let mut low = 0usize;
    let mut high = part.len();
    let target = (owner, name);
    while low < high {
        let mid = (low + high) / 2;
        let entry = &part[mid];
        if (entry.owner, entry.name) < target {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    low
}

pub fn methods_named(owner: &str, name: &str) -> core::slice::Iter<'static, MethodSig> {
    let Some(part) = find_owner_part(METHODS_PARTS, owner, |entry| entry.owner) else {
        return [].iter();
    };
    let start = method_start_in(part, owner, name);
    let mut end = start;
    while end < part.len() && part[end].owner == owner && part[end].name == name {
        end += 1;
    }
    part[start..end].iter()
}

pub fn methods_of(owner: &str) -> core::slice::Iter<'static, MethodSig> {
    let Some(part) = find_owner_part(METHODS_PARTS, owner, |entry| entry.owner) else {
        return [].iter();
    };
    let mut low = 0usize;
    let mut high = part.len();
    while low < high {
        let mid = (low + high) / 2;
        if part[mid].owner < owner {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    let start = low;
    let mut end = start;
    while end < part.len() && part[end].owner == owner {
        end += 1;
    }
    part[start..end].iter()
}

pub fn find_field(owner: &str, name: &str) -> Option<&'static FieldSig> {
    let part = find_owner_part(FIELDS_PARTS, owner, |entry| entry.owner)?;
    let target = (owner, name);
    let mut low = 0usize;
    let mut high = part.len();
    while low < high {
        let mid = (low + high) / 2;
        let entry = &part[mid];
        let key = (entry.owner, entry.name);
        match key.cmp(&target) {
            core::cmp::Ordering::Less => low = mid + 1,
            core::cmp::Ordering::Greater => high = mid,
            core::cmp::Ordering::Equal => return Some(entry),
        }
    }
    None
}

pub fn class_info(internal: &str) -> Option<&'static ClassInfo> {
    for part in CLASSES_PARTS {
        for entry in *part {
            if entry.internal == internal {
                return Some(entry);
            }
        }
    }
    None
}

pub fn is_interface(internal: &str) -> bool {
    class_info(internal).is_some_and(|entry| entry.is_interface)
}

pub fn find_field_in_hierarchy(owner: &str, name: &str) -> Option<&'static FieldSig> {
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
pub fn class_supertypes(owner: &str) -> Vec<&'static str> {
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
pub fn is_subtype_name(sub: &str, sup: &str) -> bool {
    if sub == sup {
        return true;
    }
    if sup == "java/lang/Object" {
        return true;
    }
    class_supertypes(sub).contains(&sup)
}

fn class_candidates(simple: &str) -> Vec<&'static ClassInfo> {
    let Some(part) = find_owner_part(CLASSES_PARTS, simple, |entry| entry.simple) else {
        return Vec::new();
    };
    let mut low = 0usize;
    let mut high = part.len();
    while low < high {
        let mid = (low + high) / 2;
        if part[mid].simple < simple {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    let mut result = Vec::new();
    let mut index = low;
    while index < part.len() && part[index].simple == simple {
        result.push(&part[index]);
        index += 1;
    }
    result
}

pub fn class_exists(internal: &str) -> bool {
    for part in CLASSES_PARTS {
        for entry in *part {
            if entry.internal == internal {
                return true;
            }
        }
    }
    false
}

pub fn resolve_simple_class(simple: &str, wildcard_imports: &[String]) -> Option<String> {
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

pub fn fields_of(owner: &str) -> core::slice::Iter<'static, FieldSig> {
    let Some(part) = find_owner_part(FIELDS_PARTS, owner, |entry| entry.owner) else {
        return [].iter();
    };
    let mut low = 0usize;
    let mut high = part.len();
    while low < high {
        let mid = (low + high) / 2;
        if part[mid].owner < owner {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    let start = low;
    let mut end = start;
    while end < part.len() && part[end].owner == owner {
        end += 1;
    }
    part[start..end].iter()
}

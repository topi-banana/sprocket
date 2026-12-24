use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::jdk_table::{CLASSES, ClassInfo, FIELDS, FieldSig, METHODS, MethodSig};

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

pub(crate) fn methods_named<'a>(
    owner: &'a str,
    name: &'a str,
) -> impl Iterator<Item = &'static MethodSig> + 'a {
    METHODS
        .iter()
        .filter(move |entry| entry.owner == owner && entry.name == name)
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

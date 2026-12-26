//! Generated JDK generic signatures split into lookup shards.

#![allow(clippy::all, clippy::pedantic)]

mod classes_000;
mod fields_000;
mod methods_000;
mod methods_001;
mod methods_002;
mod methods_003;
mod methods_004;
mod methods_005;
mod methods_006;
mod methods_007;
mod types;

pub(crate) use types::{GenericClass, GenericField, GenericMethod};

#[rustfmt::skip]
pub(crate) static CLASSES_PARTS: &[&[GenericClass]] = &[classes_000::ENTRIES];

#[rustfmt::skip]
pub(crate) static FIELDS_PARTS: &[&[GenericField]] = &[fields_000::ENTRIES];

#[rustfmt::skip]
pub(crate) static METHODS_PARTS: &[&[GenericMethod]] = &[methods_000::ENTRIES, methods_001::ENTRIES, methods_002::ENTRIES, methods_003::ENTRIES, methods_004::ENTRIES, methods_005::ENTRIES, methods_006::ENTRIES, methods_007::ENTRIES];

fn find_part_owner<T>(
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

pub(crate) fn class_signature(owner: &str) -> Option<&'static str> {
    let part = find_part_owner(CLASSES_PARTS, owner, |entry| entry.owner)?;
    part.binary_search_by(|entry| entry.owner.cmp(owner))
        .ok()
        .map(|index| part[index].sig)
}

pub(crate) fn field_signature(owner: &str, name: &str, desc: &str) -> Option<&'static str> {
    let part = find_part_owner(FIELDS_PARTS, owner, |entry| entry.owner)?;
    part.binary_search_by(|entry| (entry.owner, entry.name, entry.desc).cmp(&(owner, name, desc)))
        .ok()
        .map(|index| part[index].sig)
}

pub(crate) fn method_signature(owner: &str, name: &str, desc: &str) -> Option<&'static str> {
    let part = find_part_owner(METHODS_PARTS, owner, |entry| entry.owner)?;
    part.binary_search_by(|entry| (entry.owner, entry.name, entry.desc).cmp(&(owner, name, desc)))
        .ok()
        .map(|index| part[index].sig)
}

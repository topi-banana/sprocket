use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use sprocket_cst::{SyntaxKind, SyntaxNode};

use crate::model::{TypeResolver, non_trivia_text};

fn java_hex_digit(ch: char) -> Option<u32> {
    if let Some(digit) = ch.to_digit(16) {
        return Some(digit);
    }
    let code = ch as u32;
    match code {
        0xFF10..=0xFF19 => Some(code - 0xFF10),
        0xFF21..=0xFF3A => Some(code - 0xFF21 + 10),
        0xFF41..=0xFF5A => Some(code - 0xFF41 + 10),
        _ => None,
    }
}

pub(crate) fn decode_unicode_escapes(source: &str) -> (String, Vec<u32>) {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let mut mapped: Vec<u32> = Vec::with_capacity(source.len() + 1);
    let mut line = 1u32;
    let push_char = |out: &mut String, mapped: &mut Vec<u32>, ch: char, line: u32| {
        out.push(ch);
        for _ in 0..ch.len_utf8() {
            mapped.push(line);
        }
    };
    let mut index = 0usize;
    let mut was_backslash = false;
    let mut was_unicode_escape = false;
    while index < chars.len() {
        let raw = chars[index];
        let mut character = raw;
        let mut width = 1usize;
        if raw == '\\' && (!was_backslash || was_unicode_escape) {
            let start = index + 1;
            let mut p = start;
            while p < chars.len() && chars[p] == 'u' {
                p += 1;
            }
            if p == start {
                character = '\\';
                width = 1;
                was_unicode_escape = false;
                was_backslash = !was_backslash;
            } else {
                let mut code = 0u32;
                let mut valid = true;
                for offset in 0..4 {
                    let Some(ch) = chars.get(p + offset).copied() else {
                        valid = false;
                        break;
                    };
                    let Some(digit) = java_hex_digit(ch) else {
                        valid = false;
                        break;
                    };
                    code = (code << 4) | digit;
                }
                if valid {
                    let mut next_was_backslash = was_backslash;
                    width = p + 4 - index;
                    character = char::from_u32(code).unwrap_or('\u{FFFD}');
                    if (0xD800..=0xDBFF).contains(&code) {
                        let next_start = index + width;
                        if chars.get(next_start) == Some(&'\\') {
                            let mut np = next_start + 1;
                            while np < chars.len() && chars[np] == 'u' {
                                np += 1;
                            }
                            if np > next_start + 1 {
                                let mut low = 0u32;
                                let mut low_valid = true;
                                for offset in 0..4 {
                                    let Some(ch) = chars.get(np + offset).copied() else {
                                        low_valid = false;
                                        break;
                                    };
                                    let Some(digit) = java_hex_digit(ch) else {
                                        low_valid = false;
                                        break;
                                    };
                                    low = (low << 4) | digit;
                                }
                                if low_valid && (0xDC00..=0xDFFF).contains(&low) {
                                    let scalar = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                                    if let Some(combined) = char::from_u32(scalar) {
                                        character = combined;
                                        width = np + 4 - index;
                                    }
                                }
                            }
                        }
                    }
                    let old_was_backslash = next_was_backslash;
                    next_was_backslash = character == '\\' && !old_was_backslash;
                    was_unicode_escape = true;
                    was_backslash = next_was_backslash;
                } else {
                    // Broken escape: treat the backslash literally.
                    character = '\\';
                    width = 1;
                    was_unicode_escape = false;
                    was_backslash = !was_backslash;
                }
            }
        } else {
            was_backslash = false;
            was_unicode_escape = false;
        }
        push_char(&mut out, &mut mapped, character, line);
        if width == 1 && character == '\n' {
            line += 1;
        }
        index += width;
    }
    mapped.push(line);
    (out, mapped)
}

pub(crate) fn package_name(root: &SyntaxNode) -> String {
    root.child_node(SyntaxKind::PackageDecl)
        .and_then(|package| package.child_node(SyntaxKind::QualifiedName))
        .map_or_else(String::new, |name| non_trivia_text(&name))
}

fn normalize_import_path(dotted: &str, declared: &BTreeMap<String, String>) -> String {
    if let Some(internal) = declared.get(dotted) {
        return internal.clone();
    }
    let naive = dotted.replace('.', "/");
    if crate::jdk_lookup::class_exists(&naive) || declared.values().any(|value| value == &naive) {
        return naive;
    }
    let parts: Vec<&str> = dotted.split('.').collect();
    if let Some(position) = parts
        .iter()
        .position(|part| part.chars().next().is_some_and(char::is_uppercase))
    {
        let package_part = parts[..position].join("/");
        let type_part = parts[position..].join("$");
        let candidate = if package_part.is_empty() {
            type_part
        } else {
            format!("{package_part}/{type_part}")
        };
        if crate::jdk_lookup::class_exists(&candidate)
            || declared.values().any(|value| value == &candidate)
        {
            return candidate;
        }
    }
    naive
}

pub(crate) fn collect_imports(
    root: &SyntaxNode,
    resolver: &mut TypeResolver,
    declared: &BTreeMap<String, String>,
) {
    for import in root.children_nodes(SyntaxKind::ImportDecl) {
        let Some(path) = import.child_node(SyntaxKind::ImportPath) else {
            continue;
        };
        let text = non_trivia_text(&path);
        let is_static = import.child_token(SyntaxKind::KwStatic).is_some();
        if is_static {
            if let Some(prefix) = text.strip_suffix(".*") {
                resolver
                    .static_wildcard_imports
                    .push(normalize_import_path(prefix, declared));
            } else if let Some((owner, simple)) = text.rsplit_once('.') {
                let normalized = normalize_import_path(owner, declared);
                let nested = format!("{normalized}${simple}");
                if crate::jdk_lookup::class_exists(&nested)
                    || declared.values().any(|value| value == &nested)
                {
                    resolver.imports.insert(simple.to_string(), nested);
                }
                resolver
                    .static_imports
                    .insert(simple.to_string(), normalized);
            }
            continue;
        }
        if let Some(prefix) = text.strip_suffix(".*") {
            resolver.wildcard_imports.push(prefix.to_string());
        } else if let Some((_, simple)) = text.rsplit_once('.') {
            resolver
                .imports
                .insert(simple.to_string(), normalize_import_path(&text, declared));
        } else {
            let normalized = normalize_import_path(&text, declared);
            resolver.imports.insert(text.clone(), normalized);
        }
    }
}

#[allow(dead_code)]
fn _unused_model_helpers(_: &dyn core::fmt::Debug) {}

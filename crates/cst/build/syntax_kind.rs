//! Generation of `SyntaxKind`, its helper methods, and the keyword table.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use super::analysis::Analysis;
use super::naming::is_plain_keyword;

pub(super) fn render(out: &mut String, analysis: &Analysis) {
    // SyntaxKind enum.
    out.push_str("#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]\n");
    out.push_str("#[repr(u16)]\n");
    out.push_str("pub enum SyntaxKind {\n");
    let mut seen = BTreeSet::new();
    for (_, variant) in &analysis.token_names {
        assert!(
            seen.insert(variant.clone()),
            "duplicate token variant {variant}"
        );
        let _ = writeln!(out, "    {variant},");
    }
    for synthetic in [
        "Whitespace",
        "LineComment",
        "BlockComment",
        "Invalid",
        "Eof",
    ] {
        assert!(seen.insert(synthetic.to_owned()));
        let _ = writeln!(out, "    {synthetic},");
    }
    for (_, variant) in &analysis.node_names {
        assert!(
            seen.insert(variant.clone()),
            "duplicate node variant {variant}"
        );
        let _ = writeln!(out, "    {variant},");
    }
    assert!(seen.insert("Error".to_owned()));
    out.push_str("    Error,\n");
    out.push_str("}\n\n");

    // SyntaxKind helpers.
    out.push_str("impl SyntaxKind {\n");
    out.push_str("    pub const fn is_trivia(self) -> bool {\n");
    out.push_str(
        "        matches!(self, Self::Whitespace | Self::LineComment | Self::BlockComment)\n",
    );
    out.push_str("    }\n\n");
    out.push_str("    pub const fn is_comment(self) -> bool {\n");
    out.push_str("        matches!(self, Self::LineComment | Self::BlockComment)\n");
    out.push_str("    }\n\n");
    out.push_str("    pub const fn is_keyword(self) -> bool {\n        matches!(self, ");
    let mut first = true;
    for (name, variant) in &analysis.token_names {
        if is_plain_keyword(name) {
            if !first {
                out.push_str(" | ");
            }
            first = false;
            let _ = write!(out, "Self::{variant}");
        }
    }
    out.push_str(")\n    }\n\n");

    out.push_str("    pub const fn is_literal(self) -> bool {\n        matches!(self, ");
    let literals = [
        "int_literal",
        "long_literal",
        "float_literal",
        "double_literal",
        "char_literal",
        "string_literal",
    ];
    let mut first = true;
    for literal in literals {
        if let Some(variant) = analysis.token_variants.get(literal) {
            if !first {
                out.push_str(" | ");
            }
            first = false;
            let _ = write!(out, "Self::{variant}");
        }
    }
    for kw in ["null", "true", "false"] {
        if let Some(variant) = analysis.token_variants.get(kw) {
            if !first {
                out.push_str(" | ");
            }
            first = false;
            let _ = write!(out, "Self::{variant}");
        }
    }
    out.push_str(")\n    }\n\n");

    out.push_str(
        "    pub fn from_keyword(keyword: &str) -> Option<Self> {\n        match keyword {\n",
    );
    for keyword in &analysis.keywords {
        let variant = &analysis.token_variants[keyword];
        let _ = writeln!(out, "            {keyword:?} => Some(Self::{variant}),");
    }
    out.push_str("            _ => None,\n        }\n    }\n\n");

    out.push_str(
        "    pub fn from_token_name(name: &str) -> Option<Self> {\n        match name {\n",
    );
    for (name, variant) in &analysis.token_names {
        let _ = writeln!(out, "            {name:?} => Some(Self::{variant}),");
    }
    out.push_str("            _ => None,\n        }\n    }\n\n");

    out.push_str("    pub fn from_node_name(name: &str) -> Option<Self> {\n        match name {\n");
    for (name, variant) in &analysis.node_names {
        let _ = writeln!(out, "            {name:?} => Some(Self::{variant}),");
    }
    out.push_str(
        "            \"Error\" => Some(Self::Error),\n            _ => None,\n        }\n    }\n\n",
    );

    out.push_str("    pub const fn is_node(self) -> bool {\n        matches!(self, ");
    let mut first = true;
    for (_, variant) in &analysis.node_names {
        if !first {
            out.push_str(" | ");
        }
        first = false;
        let _ = write!(out, "Self::{variant}");
    }
    if !first {
        out.push_str(" | ");
    }
    out.push_str("Self::Error)\n    }\n}\n\n");

    // Token keyword lookup table constant.
    out.push_str("pub const KEYWORDS: &[(&str, SyntaxKind)] = &[\n");
    for keyword in &analysis.keywords {
        let variant = &analysis.token_variants[keyword];
        let _ = writeln!(out, "    ({keyword:?}, SyntaxKind::{variant}),");
    }
    out.push_str("];\n\n");
}

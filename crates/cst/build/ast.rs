//! Generation of the `AstNode` trait and typed AST wrapper structs.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use ungrammar::Grammar;

use super::analysis::Analysis;
use super::fields::{Field, collect_fields};

pub(super) fn render(out: &mut String, grammar: &Grammar, analysis: &Analysis) {
    // AST trait.
    out.push_str(
        "pub trait AstNode: Sized {\n\
         \x20   fn can_cast(kind: SyntaxKind) -> bool;\n\
         \x20   fn cast(syntax: SyntaxNode) -> Option<Self>;\n\
         \x20   fn syntax(&self) -> &SyntaxNode;\n\
         \x20   fn into_syntax(self) -> SyntaxNode;\n\
         }\n\n",
    );

    // Typed AST wrappers.
    for node in grammar.iter() {
        let data = &grammar[node];
        let node_name = &data.name;
        let variant = &analysis.node_variants[node_name];
        let _ = writeln!(out, "#[derive(Debug, Clone, PartialEq, Eq, Hash)]");
        let _ = writeln!(out, "pub struct {variant} {{ syntax: SyntaxNode }}");
        let _ = writeln!(out, "impl AstNode for {variant} {{");
        let _ = writeln!(
            out,
            "    fn can_cast(kind: SyntaxKind) -> bool {{ kind == SyntaxKind::{variant} }}"
        );
        let _ = writeln!(out, "    fn cast(syntax: SyntaxNode) -> Option<Self> {{");
        let _ = writeln!(
            out,
            "        Self::can_cast(syntax.kind()).then_some(Self {{ syntax }})"
        );
        let _ = writeln!(out, "    }}");
        let _ = writeln!(
            out,
            "    fn syntax(&self) -> &SyntaxNode {{ &self.syntax }}"
        );
        let _ = writeln!(
            out,
            "    fn into_syntax(self) -> SyntaxNode {{ self.syntax }}"
        );
        let _ = writeln!(out, "}}");
        let _ = writeln!(out, "impl {variant} {{");
        let _ = writeln!(
            out,
            "    pub fn new(syntax: SyntaxNode) -> Option<Self> {{ <Self as AstNode>::cast(syntax) }}"
        );
        let _ = writeln!(
            out,
            "    pub fn first_token(&self) -> Option<SyntaxToken> {{ self.syntax.first_token() }}"
        );

        let mut fields: BTreeMap<String, Field> = BTreeMap::new();
        collect_fields(grammar, &data.rule, false, &mut fields);
        for (label, field) in &fields {
            let target = &field.targets;
            let many = field.many;
            let is_node = target.nodes.len() == 1 && target.tokens.is_empty();
            let is_token = target.tokens.len() == 1 && target.nodes.is_empty();
            let node_kind = target
                .nodes
                .first()
                .and_then(|name| analysis.node_variants.get(name))
                .cloned();
            let token_kind = analysis
                .token_variants
                .get(target.tokens.first().map_or("", String::as_str))
                .cloned();
            if is_node {
                let kind = node_kind.expect("node variant");
                if many {
                    let _ = writeln!(
                        out,
                        "    pub fn {label}(&self) -> Vec<{kind}> {{ self.syntax.children_nodes(SyntaxKind::{kind}).into_iter().filter_map(<{kind} as AstNode>::cast).collect() }}"
                    );
                } else {
                    let _ = writeln!(
                        out,
                        "    pub fn {label}(&self) -> Option<{kind}> {{ self.syntax.child_node(SyntaxKind::{kind}).and_then(<{kind} as AstNode>::cast) }}"
                    );
                }
            } else if is_token {
                let kind = token_kind.expect("token variant");
                if many {
                    let _ = writeln!(
                        out,
                        "    pub fn {label}(&self) -> Vec<SyntaxToken> {{ self.syntax.children_tokens(SyntaxKind::{kind}) }}"
                    );
                } else {
                    let _ = writeln!(
                        out,
                        "    pub fn {label}(&self) -> Option<SyntaxToken> {{ self.syntax.child_token(SyntaxKind::{kind}) }}"
                    );
                }
            }
            // Multi-kind labels are intentionally not generated; the grammar
            // labels only concrete node/token fields.
        }
        let _ = writeln!(out, "}}\n");
    }
}

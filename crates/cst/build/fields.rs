//! Field-target analysis for grammar rules.

use std::collections::BTreeMap;

use ungrammar::{Grammar, Rule};

#[derive(Default, Debug)]
pub(super) struct Field {
    pub(super) targets: Targets,
    pub(super) many: bool,
}

#[derive(Default, Debug)]
pub(super) struct Targets {
    pub(super) nodes: Vec<String>,
    pub(super) tokens: Vec<String>,
}

pub(super) fn collect_fields(
    grammar: &Grammar,
    rule: &Rule,
    outer_many: bool,
    fields: &mut BTreeMap<String, Field>,
) {
    match rule {
        Rule::Seq(rules) | Rule::Alt(rules) => {
            for rule in rules {
                collect_fields(grammar, rule, outer_many, fields);
            }
        }
        Rule::Opt(inner) => collect_fields(grammar, inner, outer_many, fields),
        Rule::Rep(inner) => collect_fields(grammar, inner, true, fields),
        Rule::Labeled { label, rule } => {
            let mut targets = Targets::default();
            let many = outer_many || collect_targets(grammar, rule, &mut targets);
            let entry = fields.entry(label.clone()).or_default();
            entry.many |= many;
            for node in targets.nodes {
                if !entry.targets.nodes.contains(&node) {
                    entry.targets.nodes.push(node);
                }
            }
            for token in targets.tokens {
                if !entry.targets.tokens.contains(&token) {
                    entry.targets.tokens.push(token);
                }
            }
        }
        Rule::Node(_) | Rule::Token(_) => {}
    }
}

/// Collect concrete node/token targets under a labeled rule. Returns true if a
/// repetition was found.
fn collect_targets(grammar: &Grammar, rule: &Rule, targets: &mut Targets) -> bool {
    match rule {
        Rule::Node(node) => {
            targets.nodes.push(grammar[*node].name.clone());
            false
        }
        Rule::Token(token) => {
            targets.tokens.push(grammar[*token].name.clone());
            false
        }
        Rule::Seq(rules) | Rule::Alt(rules) => {
            let mut many = false;
            for rule in rules {
                many |= collect_targets(grammar, rule, targets);
            }
            many
        }
        Rule::Opt(inner) | Rule::Labeled { rule: inner, .. } => {
            collect_targets(grammar, inner, targets)
        }
        Rule::Rep(inner) => {
            collect_targets(grammar, inner, targets);
            true
        }
    }
}

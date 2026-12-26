//! Grammar analysis: token/node variants and keyword tables.

use std::collections::BTreeMap;

use ungrammar::Grammar;

use super::naming::{is_plain_keyword, node_variant, token_variant};

pub(super) struct Analysis {
    pub(super) token_names: Vec<(String, String)>,
    pub(super) token_variants: BTreeMap<String, String>,
    pub(super) node_names: Vec<(String, String)>,
    pub(super) node_variants: BTreeMap<String, String>,
    pub(super) keywords: Vec<String>,
}

impl Analysis {
    pub(super) fn new(grammar: &Grammar) -> Self {
        let mut token_names = Vec::new();
        let mut token_variants = BTreeMap::new();
        for token in grammar.tokens() {
            let name = grammar[token].name.clone();
            let variant = token_variant(&name);
            token_names.push((name.clone(), variant.clone()));
            token_variants.insert(name, variant);
        }

        let mut node_names = Vec::new();
        let mut node_variants = BTreeMap::new();
        for node in grammar.iter() {
            let name = grammar[node].name.clone();
            let variant = node_variant(&name);
            node_names.push((name.clone(), variant.clone()));
            node_variants.insert(name, variant);
        }

        let mut keywords = Vec::new();
        for token in grammar.tokens() {
            let name = &grammar[token].name;
            if is_plain_keyword(name) {
                keywords.push(name.clone());
            }
        }
        keywords.sort();

        Self {
            token_names,
            token_variants,
            node_names,
            node_variants,
            keywords,
        }
    }
}

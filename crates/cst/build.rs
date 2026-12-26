//! Build script generating syntax kinds and typed AST wrappers from
//! `java.ungram`.

#[path = "build/analysis.rs"]
mod analysis;
#[path = "build/ast.rs"]
mod ast;
#[path = "build/fields.rs"]
mod fields;
#[path = "build/naming.rs"]
mod naming;
#[path = "build/render.rs"]
mod render;
#[path = "build/syntax_kind.rs"]
mod syntax_kind;

use std::fs;
use std::path::PathBuf;

use ungrammar::Grammar;

fn main() {
    println!("cargo:rerun-if-changed=java.ungram");
    let source = fs::read_to_string("java.ungram")
        .expect("failed to read java.ungram")
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let grammar: Grammar = source.parse().expect("failed to parse java.ungram");
    let generated = render::generate(&grammar);
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR not set"));
    fs::write(out_dir.join("generated.rs"), generated).expect("failed to write generated.rs");
}

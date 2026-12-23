use sprocket_cst::{AstNode, ClassDecl, SyntaxKind, parse};

#[test]
fn parses_java_losslessly() {
    let source = r#"package demo;

// comment
public class Calc {
    private final int base = 1;
    public int add(int x) {
        return base + x;
    }
}
"#;
    let parsed = parse(source);
    assert!(!parsed.has_errors(), "{:?}", parsed.errors());
    assert_eq!(parsed.root().text(), source);
    assert_eq!(parsed.root().kind(), SyntaxKind::CompilationUnit);
    let type_decl = parsed
        .root()
        .child_node(SyntaxKind::TypeDecl)
        .expect("type decl");
    let class = ClassDecl::cast(type_decl.first_child_node().unwrap().clone()).expect("class");
    assert_eq!(class.name().unwrap().text(), "Calc");
    assert_eq!(class.body().unwrap().syntax().kind(), SyntaxKind::ClassBody);
}

#[test]
fn recovers_from_syntax_errors_without_losing_text() {
    let source = "public class Broken { void f( { int x = ; } }";
    let parsed = parse(source);
    assert!(parsed.has_errors());
    assert_eq!(parsed.root().text(), source);
}

#[test]
fn lexer_distinguishes_literals_and_comments() {
    let tokens = sprocket_cst::lex("\"hello\" // hi\n123L 1.5f 'c'");
    assert!(
        tokens
            .iter()
            .any(|token| token.kind == SyntaxKind::StringLiteral)
    );
    assert!(
        tokens
            .iter()
            .any(|token| token.kind == SyntaxKind::LineComment)
    );
    assert!(
        tokens
            .iter()
            .any(|token| token.kind == SyntaxKind::LongLiteral)
    );
    assert!(
        tokens
            .iter()
            .any(|token| token.kind == SyntaxKind::FloatLiteral)
    );
    assert!(
        tokens
            .iter()
            .any(|token| token.kind == SyntaxKind::CharLiteral)
    );
}

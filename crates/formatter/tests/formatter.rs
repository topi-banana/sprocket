use sprocket_cst::parse;
use sprocket_formatter::{FormatterConfig, format_source, format_source_default, is_formatted};

#[test]
fn formats_hello_with_default_config() {
    let source = "public class Hello{public static void main(String[]args){System.out.println(\"Hello, world!\");}}";
    let formatted = format_source_default(source);
    let expected = "public class Hello {\n    public static void main(String[] args) {\n        System.out.println(\"Hello, world!\");\n    }\n}\n";
    assert_eq!(formatted, expected);
    assert!(is_formatted(
        formatted.as_str(),
        &FormatterConfig::default()
    ));
}

#[test]
fn supports_tabs_and_custom_width() {
    let source = "class A { void f() { int x = 1; } }";
    let tabs = format_source(source, &FormatterConfig::new(4, true));
    assert!(tabs.contains("\tvoid f()"));
    let configured = format_source(
        "class A { void f() { int x = 1; } }",
        &FormatterConfig::new(2, false),
    );
    assert!(configured.contains("\n  void f()"));
}

#[test]
fn preserves_comments_and_literals_and_stays_valid() {
    let source = "class A {\n// hello\nString s = \"a  b\"; /* block */\n}\n";
    let formatted = format_source_default(source);
    assert!(formatted.contains("// hello"));
    assert!(formatted.contains("/* block */"));
    assert!(formatted.contains("\"a  b\""));
    assert!(!parse(&formatted).has_errors());
    assert_eq!(format_source_default(&formatted), formatted);
}

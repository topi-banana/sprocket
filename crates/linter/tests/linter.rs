use sprocket_linter::{LinterConfig, Severity, lint_source};

#[test]
fn reports_minimal_lints() {
    let source = r#"public class bad_name {
    void BadMethod() {
        int unused = 1;
        if (true) {
        }
    }
}
"#;
    let diagnostics = lint_source(source, &LinterConfig::default());
    assert!(diagnostics.iter().any(|d| d.rule == "empty-block"));
    assert!(diagnostics.iter().any(|d| d.rule == "unused-variable"));
    assert!(diagnostics.iter().filter(|d| d.rule == "naming").count() >= 2);
    assert!(diagnostics.iter().all(|d| d.severity == Severity::Warning));
}

#[test]
fn reports_type_errors_and_honors_config() {
    let source = "class T { int f() { return \"x\"; } }";
    let default = lint_source(source, &LinterConfig::default());
    assert!(
        default
            .iter()
            .any(|d| d.rule == "type" && d.severity == Severity::Error)
    );
    let disabled = LinterConfig {
        type_errors: false,
        ..LinterConfig::default()
    };
    let diagnostics = lint_source(source, &disabled);
    assert!(!diagnostics.iter().any(|d| d.rule == "type"));
}

#[test]
fn clean_source_has_no_diagnostics() {
    let source = "public class Clean { public int f() { return 1; } }";
    let diagnostics = lint_source(source, &LinterConfig::default());
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

#[test]
fn unused_variables_use_symbol_resolution_and_shadowing() {
    let source = r#"public class Scope {
    int field;
    void f() {
        int field = 1;
        {
            int shadow = 2;
            this.field = shadow;
        }
        int shadow = 3;
    }
}
"#;
    let diagnostics = lint_source(source, &LinterConfig::default());
    let unused: Vec<_> = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.rule == "unused-variable")
        .map(|diagnostic| diagnostic.message.as_str())
        .collect();
    assert_eq!(
        unused,
        vec![
            "variable `field` is never used",
            "variable `shadow` is never used"
        ]
    );
}

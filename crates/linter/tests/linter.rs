use sprocket_linter::{LinterConfig, Nullability, NullabilityRule, Severity, lint_source};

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
fn nullability_enforce_requires_annotations_on_reference_declarations() {
    let source = r#"public class Demo {
    String field;
    String f(String param) {
        String local = param;
        return local;
    }
}
"#;
    let config = LinterConfig {
        nullability: NullabilityRule::Enforce,
        ..LinterConfig::default()
    };
    let diagnostics = lint_source(source, &config);
    let missing: Vec<_> = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.rule == "nullability")
        .collect();
    assert_eq!(missing.len(), 4, "{missing:?}");
    assert!(
        missing
            .iter()
            .all(|diagnostic| diagnostic.severity == Severity::Error)
    );
    assert!(
        missing
            .iter()
            .any(|diagnostic| diagnostic.message.contains("field `field`"))
    );
    assert!(
        missing
            .iter()
            .any(|diagnostic| diagnostic.message.contains("parameter `param`"))
    );
    assert!(
        missing
            .iter()
            .any(|diagnostic| diagnostic.message.contains("local variable `local`"))
    );
    assert!(
        missing
            .iter()
            .any(|diagnostic| diagnostic.message.contains("method return type `f`"))
    );
}

#[test]
fn nullability_allows_non_null_and_rejects_nullable_calls() {
    let source = r#"public class Demo {
    @NonNull String safe(@NonNull String value) {
        @NonNull String local = value;
        return local.trim();
    }
    int unsafe(@Nullable String value) {
        return value.length();
    }
}
"#;
    let config = LinterConfig {
        nullability: NullabilityRule::Enforce,
        ..LinterConfig::default()
    };
    let diagnostics = lint_source(source, &config);
    let nullability: Vec<_> = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.rule == "nullability")
        .collect();
    assert_eq!(nullability.len(), 1, "{nullability:?}");
    assert!(nullability[0].message.contains("`length`"));
    assert!(nullability[0].message.contains("nullable"));
}

#[test]
fn nullability_defaults_apply_when_annotations_are_missing() {
    let source = "class Demo { int f(String value) { return value.length(); } }";
    let nullable = lint_source(
        source,
        &LinterConfig {
            nullability: NullabilityRule::Default(Nullability::Nullable),
            ..LinterConfig::default()
        },
    );
    let diagnostics: Vec<_> = nullable
        .iter()
        .filter(|diagnostic| diagnostic.rule == "nullability")
        .collect();
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert!(diagnostics[0].message.contains("nullable"));

    let non_null = lint_source(
        source,
        &LinterConfig {
            nullability: NullabilityRule::Default(Nullability::NonNull),
            ..LinterConfig::default()
        },
    );
    assert!(
        !non_null
            .iter()
            .any(|diagnostic| diagnostic.rule == "nullability")
    );
}

#[test]
fn nullability_tracks_annotated_return_values() {
    let source = r#"class Demo {
    @Nullable String maybe() { return null; }
    int f() { return maybe().length(); }
}"#;
    let diagnostics = lint_source(source, &LinterConfig::default());
    let nullability: Vec<_> = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.rule == "nullability")
        .collect();
    assert_eq!(nullability.len(), 1, "{nullability:?}");
    assert!(nullability[0].message.contains("`length`"));
}

#[test]
fn nullability_reports_conflicting_annotations() {
    let source = "class Demo { @Nullable @NonNull String value; }";
    let diagnostics = lint_source(source, &LinterConfig::default());
    let nullability: Vec<_> = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.rule == "nullability")
        .collect();
    assert_eq!(nullability.len(), 1, "{nullability:?}");
    assert!(nullability[0].message.contains("conflicting"));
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

use sprocket_types::infer_source;

#[test]
fn infers_valid_program_without_errors() {
    let source = r#"package demo;
public class Calc {
    private int base;
    public Calc(int base) {
        this.base = base;
    }
    public int add(int x) {
        int result = base + x;
        if (result > 10) {
            return result * 2;
        }
        return "oops".length();
    }
}
"#;
    let result = infer_source(source);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert!(!result.expression_types.is_empty());
}

#[test]
fn reports_return_and_assignment_errors() {
    let source = r#"public class Broken {
    int field = "text";
    int value() {
        return "nope";
    }
    void f() {
        int x = true;
    }
}
"#;
    let result = infer_source(source);
    assert!(result.has_errors());
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.message.contains("return"))
    );
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.message.contains("variable initializer"))
    );
}

#[test]
fn resolves_string_and_array_types() {
    let source = r#"public class Types {
    int len(String s) { return s.length(); }
    int count(int[] xs) { return xs.length; }
    String join(String a, String b) { return a + b; }
}
"#;
    let result = infer_source(source);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
}

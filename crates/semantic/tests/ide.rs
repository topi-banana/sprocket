use sprocket_semantic::ide::{
    Analysis, Diagnostic, FileId, OccurrenceKind, Resolution, ScopeKind, SourceFile, SymbolKind,
    Ty, Workspace,
};

#[test]
fn reports_shadowing_and_field_references_accurately() {
    let source = r#"class Demo {
        int field;
        void f(int p) {
            int x = 1;
            { int x = 2; System.out.println(x); }
            int y = this.field;
        }
    }"#;
    let analysis = Analysis::from_source(source);
    let errors: Vec<_> = analysis.diagnostics().collect();
    assert!(errors.is_empty(), "{errors:?}");
    let mut xs: Vec<_> = analysis
        .symbols()
        .iter()
        .filter(|symbol| symbol.name == "x")
        .collect();
    xs.sort_by_key(|symbol| symbol.name_range.start());
    assert_eq!(xs.len(), 2);
    let outer_x = xs[0];
    let inner_x = xs[1];
    assert_eq!(analysis.reference_count(outer_x.id), 0);
    assert_eq!(analysis.reference_count(inner_x.id), 1);
    let field = analysis
        .symbols()
        .iter()
        .find(|symbol| symbol.name == "field")
        .unwrap();
    assert_eq!(analysis.reference_count(field.id), 1);
    let y = analysis
        .symbols()
        .iter()
        .find(|symbol| symbol.name == "y")
        .unwrap();
    assert_eq!(y.ty, Ty::Int);
    assert!(
        analysis
            .scopes_in_file(FileId(0))
            .any(|scope| scope.kind == ScopeKind::Block)
    );
    assert!(analysis.occurrences().iter().any(|occurrence| {
        occurrence.kind == OccurrenceKind::FieldAccess
            && occurrence.resolution == Resolution::Symbol(field.id)
    }));
}

#[test]
fn records_declaration_annotations_by_simple_name() {
    let source = r#"class Demo {
        @javax.annotation.Nullable String get(@NonNull String input) {
            return input;
        }
    }"#;
    let analysis = Analysis::from_source(source);
    let method = analysis
        .symbols()
        .iter()
        .find(|symbol| symbol.name == "get" && symbol.kind == SymbolKind::Method)
        .expect("method");
    assert!(method.has_annotation("Nullable"));
    assert!(!method.has_annotation("NonNull"));
    let input = analysis
        .symbols()
        .iter()
        .find(|symbol| symbol.name == "input" && symbol.kind == SymbolKind::Parameter)
        .expect("parameter");
    assert!(input.has_annotation("NonNull"));
    assert!(!input.has_annotation("Nullable"));
}

#[test]
fn resolves_across_workspace_files_and_jdk_members() {
    let files = [
        SourceFile::new(
            "A.java",
            "package demo; public class A { public int value() { return 1; } }",
        ),
        SourceFile::new(
            "B.java",
            "package demo; public class B { int use(A a) { return a.value() + \"x\".length(); } }",
        ),
    ];
    let analysis = Analysis::from_sources(&files);
    let errors: Vec<_> = analysis.diagnostics().collect();
    assert!(errors.is_empty(), "{errors:?}");
    let a_class = analysis
        .symbols()
        .iter()
        .find(|symbol| symbol.name == "A" && symbol.kind == SymbolKind::Class)
        .unwrap();
    let value_method = analysis
        .symbols()
        .iter()
        .find(|symbol| symbol.name == "value" && symbol.kind == SymbolKind::Method)
        .unwrap();
    let file_b = analysis.file_by_name("B.java").unwrap();
    assert!(analysis.occurrences_in_file(file_b).any(|occurrence| {
        occurrence.kind == OccurrenceKind::Type
            && occurrence.resolution == Resolution::Symbol(a_class.id)
    }));
    assert!(analysis.occurrences_in_file(file_b).any(|occurrence| {
        occurrence.kind == OccurrenceKind::Call
            && occurrence.resolution == Resolution::Symbol(value_method.id)
            && occurrence.ty == Ty::Int
    }));
    assert!(analysis.occurrences_in_file(file_b).any(|occurrence| {
        matches!(occurrence.resolution, Resolution::External { .. }) && occurrence.ty == Ty::Int
    }));
    let mut workspace = Workspace::new();
    for file in files {
        workspace.add_file(file);
    }
    assert_eq!(workspace.analyze().files().len(), 2);
}

#[test]
fn resolves_inherited_members_and_overloads() {
    let source = r#"class Base {
        int baseField;
        int m(int x) { return x; }
        int m(String s) { return s.length(); }
    }
    class Sub extends Base {
        int f() { return baseField + m(1) + m("s"); }
    }"#;
    let analysis = Analysis::from_source(source);
    let errors: Vec<_> = analysis.diagnostics().collect();
    assert!(errors.is_empty(), "{errors:?}");
    let base_field = analysis
        .symbols()
        .iter()
        .find(|s| s.name == "baseField")
        .unwrap();
    assert!(analysis.reference_count(base_field.id) >= 1);
}

#[test]
fn tolerates_incomplete_sources_without_panicking() {
    let sources = [
        "class Broken { void f( { int x = ; x + 1",
        "package a.; import ; class C extends { int x = \"",
        "class A { void f() { if (x { System.out.println( } }",
    ];
    for source in sources {
        let analysis = Analysis::from_source(source);
        assert!(!analysis.scopes().is_empty());
        let _ = analysis.syntax_diagnostics_in_file(FileId(0)).count();
    }
}

#[test]
fn separates_diagnostics_from_resolution_facts() {
    let source = "class E { String f() { return 1; } }";
    let analysis = Analysis::from_source(source);
    let diagnostics: Vec<_> = analysis.diagnostics().collect();
    assert!(!diagnostics.is_empty());
    assert!(diagnostics[0].1.message.contains("return"));
    assert!(analysis.occurrences().iter().any(|occurrence| {
        occurrence.kind == OccurrenceKind::Type
            && matches!(occurrence.resolution, Resolution::External { .. })
    }));
    let _ = Diagnostic::new("x", "x", sprocket_cst::TextRange::new(0, 0));
}

const JAVA_KEYWORDS: &[&str] = &[
    "abstract",
    "assert",
    "boolean",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extends",
    "final",
    "finally",
    "float",
    "for",
    "goto",
    "if",
    "implements",
    "import",
    "instanceof",
    "int",
    "interface",
    "long",
    "native",
    "new",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "static",
    "strictfp",
    "super",
    "switch",
    "synchronized",
    "this",
    "throw",
    "throws",
    "transient",
    "try",
    "void",
    "volatile",
    "while",
    "record",
    "sealed",
    "permits",
    "var",
    "yield",
];

pub(super) fn java_package_name(name: &str) -> String {
    let mut package = String::with_capacity(name.len());
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            package.push(ch.to_ascii_lowercase());
        } else {
            package.push('_');
        }
    }
    if package.is_empty() || package.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
        package.insert(0, '_');
    }
    if JAVA_KEYWORDS.contains(&package.as_str()) {
        package.push('_');
    }
    package
}

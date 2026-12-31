use super::*;

#[derive(Debug, Clone, Default)]
pub struct SourceTypeMeta {
    pub type_params: Vec<String>,
    pub static_nested: bool,
}
pub struct TypeResolver {
    pub package: String,
    pub imports: BTreeMap<String, String>,
    pub wildcard_imports: Vec<String>,
    pub declared: BTreeMap<String, String>,
    pub annotation_retention: BTreeMap<String, u8>,
    pub static_imports: BTreeMap<String, String>,
    pub static_wildcard_imports: Vec<String>,
    pub array_annotation_elements: BTreeSet<String>,
    pub interface_types: BTreeSet<String>,
    pub repeatable_containers: BTreeMap<String, String>,
    pub type_meta: BTreeMap<String, SourceTypeMeta>,
}
impl Default for TypeResolver {
    fn default() -> Self {
        Self::new()
    }
}

impl TypeResolver {
    pub fn new() -> Self {
        Self {
            package: String::new(),
            imports: BTreeMap::new(),
            wildcard_imports: Vec::new(),
            declared: BTreeMap::new(),
            annotation_retention: BTreeMap::new(),
            static_imports: BTreeMap::new(),
            static_wildcard_imports: Vec::new(),
            array_annotation_elements: BTreeSet::new(),
            interface_types: BTreeSet::new(),
            repeatable_containers: BTreeMap::new(),
            type_meta: BTreeMap::new(),
        }
    }

    pub fn resolve_name(&self, name: &str) -> String {
        resolve_type_name(
            &self.imports,
            &self.wildcard_imports,
            &self.package,
            &self.declared,
            name,
        )
        .unwrap_or_else(|| name.to_string())
    }
}
pub fn java_lang_class(name: &str) -> Option<String> {
    let known = matches!(
        name,
        "String"
            | "Object"
            | "System"
            | "Math"
            | "Integer"
            | "Long"
            | "Double"
            | "Float"
            | "Boolean"
            | "Character"
            | "Byte"
            | "Short"
            | "StringBuilder"
            | "StringBuffer"
            | "CharSequence"
            | "Number"
            | "Class"
            | "Enum"
            | "Record"
            | "Throwable"
            | "Exception"
            | "RuntimeException"
            | "Error"
            | "AssertionError"
            | "Void"
            | "Runnable"
            | "Thread"
            | "Comparable"
            | "Iterable"
            | "Cloneable"
            | "AutoCloseable"
            | "ClassLoader"
            | "IllegalArgumentException"
            | "IllegalStateException"
            | "NullPointerException"
            | "UnsupportedOperationException"
            | "IndexOutOfBoundsException"
            | "ArrayIndexOutOfBoundsException"
            | "StringIndexOutOfBoundsException"
            | "ArithmeticException"
            | "ClassCastException"
            | "NumberFormatException"
            | "SecurityException"
            | "StackOverflowError"
            | "OutOfMemoryError"
            | "Override"
            | "Deprecated"
            | "SuppressWarnings"
            | "FunctionalInterface"
            | "SafeVarargs"
    );
    known.then(|| format!("java/lang/{name}"))
}
pub fn resolve_type_name(
    imports: &BTreeMap<String, String>,
    wildcard_imports: &[String],
    package: &str,
    declared: &BTreeMap<String, String>,
    name: &str,
) -> Option<String> {
    if let Some(internal) = declared.get(name) {
        return Some(internal.clone());
    }
    if let Some(imported) = imports.get(name) {
        return Some(imported.replace('.', "/"));
    }
    if name.contains('.') {
        let parts: Vec<&str> = name.split('.').collect();
        let first_upper = parts
            .iter()
            .position(|part| part.chars().next().is_some_and(char::is_uppercase));
        if let Some(position) = first_upper {
            if position == 0 {
                let base = resolve_simple_type_name(
                    imports,
                    wildcard_imports,
                    package,
                    declared,
                    parts[0],
                )?;
                let rest_dollar = parts[1..].join("$");
                let nested = format!("{base}${rest_dollar}");
                if sprocket_jdk::class_exists(&nested)
                    || declared.values().any(|value| value == &nested)
                {
                    return Some(nested);
                }
                return Some(format!("{base}/{}", parts[1..].join("/")));
            }
            let package_part = parts[..position].join("/");
            let type_part = parts[position..].join("$");
            return Some(format!("{package_part}/{type_part}"));
        }
        return Some(name.replace('.', "/"));
    }
    resolve_simple_type_name(imports, wildcard_imports, package, declared, name)
}
pub fn resolve_simple_type_name(
    imports: &BTreeMap<String, String>,
    wildcard_imports: &[String],
    package: &str,
    declared: &BTreeMap<String, String>,
    name: &str,
) -> Option<String> {
    if let Some(imported) = imports.get(name) {
        return Some(imported.replace('.', "/"));
    }
    if let Some(internal) = declared.get(name) {
        return Some(internal.clone());
    }
    if !package.is_empty() {
        let candidate = format!("{}/{}", package.replace('.', "/"), name);
        if declared.values().any(|value| value == &candidate) {
            return Some(candidate);
        }
    }
    if let Some(lang) = java_lang_class(name) {
        return Some(lang);
    }
    if let Some(resolved) = sprocket_jdk::resolve_simple_class(name, wildcard_imports) {
        return Some(resolved);
    }
    for prefix in wildcard_imports {
        if !prefix.is_empty() {
            return Some(format!("{}/{}", prefix.replace('.', "/"), name));
        }
    }
    None
}

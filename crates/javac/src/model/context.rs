use super::*;

pub(crate) struct ExtractContext<'a> {
    pub source_name: &'a str,
    pub lines: &'a LineMap,
    pub resolver: &'a TypeResolver,
    pub errors: &'a mut Vec<ModelError>,
    pub type_var_names: Vec<String>,
    pub type_var_erasures: BTreeMap<String, JType>,
    pub source: &'a str,
    pub current_class: String,
    pub current_depth: u32,
    pub current_this_level: u32,
    pub current_nest_root: String,
    pub current_method: Option<(String, String, bool)>,
    pub local_class_counts: BTreeMap<String, usize>,
    pub local_classes: Vec<ClassDecl>,
    pub local_types: BTreeMap<String, String>,
    pub generic_enclosing_classes: BTreeSet<String>,
    pub type_supers: BTreeMap<String, (String, Vec<String>)>,
    pub enclosing_type_args: BTreeMap<String, String>,
    pub class_stack: Vec<(String, u32, bool, bool)>,
    pub in_ctor_prologue: bool,
}
#[derive(Debug, Clone)]
pub(crate) struct ModelError {
    pub file: String,
    pub line: u32,
    pub column: u32,
    pub message: String,
}
impl ExtractContext<'_> {
    pub(crate) fn error(&mut self, node: &SyntaxNode, message: impl Into<String>) {
        let offset = node.range().start();
        self.errors.push(ModelError {
            file: self.source_name.to_string(),
            line: self.lines.line(offset),
            column: 1,
            message: message.into(),
        });
    }
}

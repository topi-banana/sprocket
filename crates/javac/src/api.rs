use alloc::string::String;
use alloc::vec::Vec;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CompileOptions {
    /// Java release number (for example `17` or `21`), or `None` for the
    /// current JDK 27 class file version.
    pub release: Option<u32>,
    /// Emit `LocalVariableTable` attributes (javac `-g`).
    pub debug_info: bool,
    /// Emit `MethodParameters` attributes (javac `-parameters`).
    pub parameters: bool,
}

impl CompileOptions {
    #[must_use]
    pub const fn major_version(&self) -> u16 {
        match self.release {
            None => 71,
            Some(8) => 52,
            Some(release) if release >= 9 => (release + 44) as u16,
            Some(release) => (release + 44) as u16,
        }
    }
}

/// A Java source file.
#[derive(Debug, Clone)]
pub struct Source {
    pub name: String,
    pub text: String,
}

impl Source {
    #[must_use]
    pub fn new(name: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            text: text.into(),
        }
    }
}

/// A generated class file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassFile {
    /// Internal class name such as `demo/Calc`.
    pub internal_name: String,
    /// Raw class file bytes.
    pub bytes: Vec<u8>,
}

impl ClassFile {
    /// Relative path of this class file (`demo/Calc.class`).
    #[must_use]
    pub fn path(&self) -> String {
        alloc::format!("{}.class", self.internal_name)
    }
}

/// A compiler diagnostic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileDiagnostic {
    pub file: String,
    pub line: u32,
    pub column: u32,
    pub message: String,
}

/// Result of compiling one or more sources.
#[derive(Debug, Clone, Default)]
pub struct CompileResult {
    pub classes: Vec<ClassFile>,
    pub diagnostics: Vec<CompileDiagnostic>,
}

impl CompileResult {
    #[must_use]
    pub fn ok(&self) -> bool {
        self.diagnostics.is_empty()
    }
}

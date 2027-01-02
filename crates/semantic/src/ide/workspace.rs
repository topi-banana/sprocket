use alloc::string::String;
use alloc::vec::Vec;

use super::{Analysis, FileId};

/// A Java source file supplied to the semantic analyzer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    /// Stable file name, typically a path or an editor URI.
    pub name: String,
    /// Source text.
    pub text: String,
}

impl SourceFile {
    #[must_use]
    pub fn new(name: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            text: text.into(),
        }
    }
}

/// A mutable collection of source files analyzed together.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Workspace {
    files: Vec<SourceFile>,
}

impl Workspace {
    #[must_use]
    pub const fn new() -> Self {
        Self { files: Vec::new() }
    }

    #[must_use]
    pub fn files(&self) -> &[SourceFile] {
        &self.files
    }

    /// Add a source file, returning its stable [`FileId`].
    pub fn add_file(&mut self, file: SourceFile) -> FileId {
        let id = FileId(self.files.len() as u32);
        self.files.push(file);
        id
    }

    /// Add or replace a source file by name, returning its [`FileId`].
    pub fn set_source(&mut self, name: impl Into<String>, text: impl Into<String>) -> FileId {
        let name = name.into();
        let text = text.into();
        if let Some(index) = self.files.iter().position(|file| file.name == name) {
            self.files[index].text = text;
            return FileId(index as u32);
        }
        self.files.push(SourceFile { name, text });
        FileId((self.files.len() - 1) as u32)
    }

    pub fn remove_file(&mut self, name: &str) -> Option<SourceFile> {
        let index = self.files.iter().position(|file| file.name == name)?;
        Some(self.files.remove(index))
    }

    pub fn clear(&mut self) {
        self.files.clear();
    }

    /// Analyze every file in the workspace together.
    #[must_use]
    pub fn analyze(&self) -> Analysis {
        Analysis::from_sources(&self.files)
    }
}

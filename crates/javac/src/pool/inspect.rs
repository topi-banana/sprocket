use alloc::string::String;
use alloc::vec::Vec;

use super::{ConstantPool, CpEntry};

impl ConstantPool {
    #[allow(dead_code)]
    pub(crate) fn existing_class_index(&self, name: &str) -> Option<u16> {
        self.class_map.get(name).copied()
    }

    #[allow(dead_code)]
    pub(crate) fn class_names(&self) -> Vec<&str> {
        self.class_map.keys().map(String::as_str).collect()
    }

    pub(crate) fn entries(&self) -> &[Option<CpEntry>] {
        &self.entries
    }

    pub(crate) fn utf8_at(&self, index: u16) -> Option<&str> {
        let entry = self.entries.get((index as usize).wrapping_sub(1))?;
        match entry {
            Some(CpEntry::Utf8(value)) => Some(value.as_str()),
            _ => None,
        }
    }

    #[allow(dead_code)]
    pub(crate) fn class_names_in_order(&self) -> Vec<String> {
        let mut names = Vec::new();
        for entry in &self.entries {
            if let Some(CpEntry::Class(utf8_index)) = entry
                && let Some(Some(CpEntry::Utf8(name))) =
                    self.entries.get((*utf8_index as usize).wrapping_sub(1))
            {
                names.push(name.clone());
            }
        }
        names
    }
}

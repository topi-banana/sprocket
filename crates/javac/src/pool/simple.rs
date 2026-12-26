use super::{ConstantPool, CpEntry};

impl ConstantPool {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(super) fn next_index(&self) -> u16 {
        (self.entries.len() + 1) as u16
    }

    pub(super) fn push(&mut self, entry: CpEntry) -> u16 {
        let index = self.next_index();
        self.entries.push(Some(entry));
        index
    }

    pub(crate) fn utf8(&mut self, value: &str) -> u16 {
        if let Some(index) = self.utf8_map.get(value) {
            return *index;
        }
        let index = self.push(CpEntry::Utf8(value.into()));
        self.utf8_map.insert(value.into(), index);
        index
    }

    pub(super) fn ensure_class_slot(&mut self, name: &str) -> u16 {
        if let Some(index) = self.class_map.get(name) {
            return *index;
        }
        let index = self.next_index();
        self.entries.push(Some(CpEntry::Class(0)));
        self.class_map.insert(name.into(), index);
        index
    }

    pub(super) fn fill_class(&mut self, name: &str, index: u16) {
        if let Some(CpEntry::Class(utf8_index)) = &self.entries[(index - 1) as usize]
            && *utf8_index != 0
        {
            return;
        }
        let name_index = self.utf8(name);
        self.entries[(index - 1) as usize] = Some(CpEntry::Class(name_index));
    }

    pub(crate) fn class(&mut self, name: &str) -> u16 {
        let index = self.ensure_class_slot(name);
        self.fill_class(name, index);
        index
    }

    pub(crate) fn string(&mut self, value: &str) -> u16 {
        if let Some(index) = self.string_map.get(value) {
            return *index;
        }
        let index = self.next_index();
        self.entries.push(Some(CpEntry::String(0)));
        self.string_map.insert(value.into(), index);
        let utf8 = self.utf8(value);
        self.entries[(index - 1) as usize] = Some(CpEntry::String(utf8));
        index
    }

    pub(crate) fn integer(&mut self, value: i32) -> u16 {
        if let Some(index) = self.int_map.get(&value) {
            return *index;
        }
        let index = self.push(CpEntry::Integer(value));
        self.int_map.insert(value, index);
        index
    }

    pub(crate) fn float(&mut self, bits: u32) -> u16 {
        if let Some(index) = self.float_map.get(&bits) {
            return *index;
        }
        let index = self.push(CpEntry::Float(bits));
        self.float_map.insert(bits, index);
        index
    }

    pub(crate) fn long(&mut self, value: i64) -> u16 {
        if let Some(index) = self.long_map.get(&value) {
            return *index;
        }
        let index = self.push(CpEntry::Long(value));
        self.entries.push(None);
        self.long_map.insert(value, index);
        index
    }

    pub(crate) fn double(&mut self, bits: u64) -> u16 {
        if let Some(index) = self.double_map.get(&bits) {
            return *index;
        }
        let index = self.push(CpEntry::Double(bits));
        self.entries.push(None);
        self.double_map.insert(bits, index);
        index
    }

    pub(super) fn ensure_name_and_type_slot(&mut self, name: &str, descriptor: &str) -> u16 {
        let key = (name.into(), descriptor.into());
        if let Some(index) = self.name_and_type_map.get(&key) {
            return *index;
        }
        let index = self.next_index();
        self.entries.push(Some(CpEntry::NameAndType(0, 0)));
        self.name_and_type_map.insert(key, index);
        index
    }

    pub(super) fn fill_name_and_type(&mut self, name: &str, descriptor: &str, index: u16) {
        if let Some(CpEntry::NameAndType(name_index, descriptor_index)) =
            &self.entries[(index - 1) as usize]
            && *name_index != 0
            && *descriptor_index != 0
        {
            return;
        }
        let name_index = self.utf8(name);
        let descriptor_index = self.utf8(descriptor);
        self.entries[(index - 1) as usize] =
            Some(CpEntry::NameAndType(name_index, descriptor_index));
    }

    pub(crate) fn name_and_type(&mut self, name: &str, descriptor: &str) -> u16 {
        let index = self.ensure_name_and_type_slot(name, descriptor);
        self.fill_name_and_type(name, descriptor, index);
        index
    }
}

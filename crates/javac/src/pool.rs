use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Debug, Clone)]
pub(crate) enum CpEntry {
    Utf8(String),
    Integer(i32),
    Float(u32),
    Long(i64),
    Double(u64),
    Class(u16),
    String(u16),
    Fieldref(u16, u16),
    Methodref(u16, u16),
    #[allow(dead_code)]
    InterfaceMethodref(u16, u16),
    NameAndType(u16, u16),
    MethodHandle(u8, u16),
    InvokeDynamic(u16, u16),
}

#[derive(Debug, Default)]
pub(crate) struct ConstantPool {
    entries: Vec<Option<CpEntry>>,
    utf8_map: BTreeMap<String, u16>,
    class_map: BTreeMap<String, u16>,
    string_map: BTreeMap<String, u16>,
    int_map: BTreeMap<i32, u16>,
    float_map: BTreeMap<u32, u16>,
    long_map: BTreeMap<i64, u16>,
    double_map: BTreeMap<u64, u16>,
    name_and_type_map: BTreeMap<(String, String), u16>,
    fieldref_map: BTreeMap<(String, String, String), u16>,
    methodref_map: BTreeMap<(String, String, String), u16>,
    #[allow(dead_code)]
    interface_methodref_map: BTreeMap<(String, String, String), u16>,
    method_handle_map: BTreeMap<(u8, String, String, String), u16>,
    invoke_dynamic_map: BTreeMap<(u16, String, String), u16>,
}

impl ConstantPool {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    fn next_index(&self) -> u16 {
        (self.entries.len() + 1) as u16
    }

    fn push(&mut self, entry: CpEntry) -> u16 {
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

    fn ensure_class_slot(&mut self, name: &str) -> u16 {
        if let Some(index) = self.class_map.get(name) {
            return *index;
        }
        let index = self.next_index();
        self.entries.push(Some(CpEntry::Class(0)));
        self.class_map.insert(name.into(), index);
        index
    }

    fn fill_class(&mut self, name: &str, index: u16) {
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

    fn ensure_name_and_type_slot(&mut self, name: &str, descriptor: &str) -> u16 {
        let key = (name.into(), descriptor.into());
        if let Some(index) = self.name_and_type_map.get(&key) {
            return *index;
        }
        let index = self.next_index();
        self.entries.push(Some(CpEntry::NameAndType(0, 0)));
        self.name_and_type_map.insert(key, index);
        index
    }

    fn fill_name_and_type(&mut self, name: &str, descriptor: &str, index: u16) {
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

    pub(crate) fn fieldref(&mut self, owner: &str, name: &str, descriptor: &str) -> u16 {
        let key = (owner.into(), name.into(), descriptor.into());
        if let Some(index) = self.fieldref_map.get(&key) {
            return *index;
        }
        let index = self.next_index();
        self.entries.push(Some(CpEntry::Fieldref(0, 0)));
        self.fieldref_map.insert(key, index);
        let class_index = self.ensure_class_slot(owner);
        let nat_index = self.ensure_name_and_type_slot(name, descriptor);
        self.fill_class(owner, class_index);
        self.fill_name_and_type(name, descriptor, nat_index);
        self.entries[(index - 1) as usize] = Some(CpEntry::Fieldref(class_index, nat_index));
        index
    }

    pub(crate) fn methodref(&mut self, owner: &str, name: &str, descriptor: &str) -> u16 {
        let key = (owner.into(), name.into(), descriptor.into());
        if let Some(index) = self.methodref_map.get(&key) {
            return *index;
        }
        let index = self.next_index();
        self.entries.push(Some(CpEntry::Methodref(0, 0)));
        self.methodref_map.insert(key, index);
        let class_index = self.ensure_class_slot(owner);
        let nat_index = self.ensure_name_and_type_slot(name, descriptor);
        self.fill_class(owner, class_index);
        self.fill_name_and_type(name, descriptor, nat_index);
        self.entries[(index - 1) as usize] = Some(CpEntry::Methodref(class_index, nat_index));
        index
    }

    #[allow(dead_code)]
    pub(crate) fn interface_methodref(&mut self, owner: &str, name: &str, descriptor: &str) -> u16 {
        let key = (owner.into(), name.into(), descriptor.into());
        if let Some(index) = self.interface_methodref_map.get(&key) {
            return *index;
        }
        let index = self.next_index();
        self.entries.push(Some(CpEntry::InterfaceMethodref(0, 0)));
        self.interface_methodref_map.insert(key, index);
        let class_index = self.ensure_class_slot(owner);
        let nat_index = self.ensure_name_and_type_slot(name, descriptor);
        self.fill_class(owner, class_index);
        self.fill_name_and_type(name, descriptor, nat_index);
        self.entries[(index - 1) as usize] =
            Some(CpEntry::InterfaceMethodref(class_index, nat_index));
        index
    }

    pub(crate) fn method_handle(
        &mut self,
        kind: u8,
        owner: &str,
        name: &str,
        descriptor: &str,
    ) -> u16 {
        let key = (kind, owner.into(), name.into(), descriptor.into());
        if let Some(index) = self.method_handle_map.get(&key) {
            return *index;
        }
        let index = self.next_index();
        self.entries.push(Some(CpEntry::MethodHandle(kind, 0)));
        self.method_handle_map.insert(key, index);
        let reference_index = self.methodref(owner, name, descriptor);
        self.entries[(index - 1) as usize] = Some(CpEntry::MethodHandle(kind, reference_index));
        index
    }

    pub(crate) fn invoke_dynamic(
        &mut self,
        bootstrap_index: u16,
        name: &str,
        descriptor: &str,
    ) -> u16 {
        let key = (bootstrap_index, name.into(), descriptor.into());
        if let Some(index) = self.invoke_dynamic_map.get(&key) {
            return *index;
        }
        let index = self.next_index();
        self.entries.push(Some(CpEntry::InvokeDynamic(0, 0)));
        self.invoke_dynamic_map.insert(key, index);
        let nat_index = self.ensure_name_and_type_slot(name, descriptor);
        self.fill_name_and_type(name, descriptor, nat_index);
        self.entries[(index - 1) as usize] =
            Some(CpEntry::InvokeDynamic(bootstrap_index, nat_index));
        index
    }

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

    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        push_u2(out, self.entries.len() as u16 + 1);
        for entry in &self.entries {
            let Some(entry) = entry else {
                continue;
            };
            match entry {
                CpEntry::Utf8(value) => {
                    let bytes = encode_modified_utf8(value);
                    out.push(1);
                    push_u2(out, bytes.len() as u16);
                    out.extend_from_slice(&bytes);
                }
                CpEntry::Integer(value) => {
                    out.push(3);
                    out.extend_from_slice(&value.to_be_bytes());
                }
                CpEntry::Float(bits) => {
                    out.push(4);
                    out.extend_from_slice(&bits.to_be_bytes());
                }
                CpEntry::Long(value) => {
                    out.push(5);
                    out.extend_from_slice(&value.to_be_bytes());
                }
                CpEntry::Double(bits) => {
                    out.push(6);
                    out.extend_from_slice(&bits.to_be_bytes());
                }
                CpEntry::Class(index) => {
                    out.push(7);
                    push_u2(out, *index);
                }
                CpEntry::String(index) => {
                    out.push(8);
                    push_u2(out, *index);
                }
                CpEntry::Fieldref(class, nat) => {
                    out.push(9);
                    push_u2(out, *class);
                    push_u2(out, *nat);
                }
                CpEntry::Methodref(class, nat) => {
                    out.push(10);
                    push_u2(out, *class);
                    push_u2(out, *nat);
                }
                CpEntry::InterfaceMethodref(class, nat) => {
                    out.push(11);
                    push_u2(out, *class);
                    push_u2(out, *nat);
                }
                CpEntry::NameAndType(name, descriptor) => {
                    out.push(12);
                    push_u2(out, *name);
                    push_u2(out, *descriptor);
                }
                CpEntry::MethodHandle(kind, reference) => {
                    out.push(15);
                    out.push(*kind);
                    push_u2(out, *reference);
                }
                CpEntry::InvokeDynamic(bootstrap, nat) => {
                    out.push(18);
                    push_u2(out, *bootstrap);
                    push_u2(out, *nat);
                }
            }
        }
    }
}

pub(crate) fn push_u2(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_be_bytes());
}

pub(crate) fn push_u4(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_be_bytes());
}

fn encode_modified_utf8(value: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for ch in value.chars() {
        let code = ch as u32;
        if code == 0 {
            out.extend_from_slice(&[0xC0, 0x80]);
        } else if code <= 0x7F {
            out.push(code as u8);
        } else if code <= 0x7FF {
            out.push((0xC0 | (code >> 6)) as u8);
            out.push((0x80 | (code & 0x3F)) as u8);
        } else if code <= 0xFFFF {
            out.push((0xE0 | (code >> 12)) as u8);
            out.push((0x80 | ((code >> 6) & 0x3F)) as u8);
            out.push((0x80 | (code & 0x3F)) as u8);
        } else {
            let adjusted = code - 0x10000;
            let high = 0xD800 + (adjusted >> 10);
            let low = 0xDC00 + (adjusted & 0x3FF);
            for unit in [high, low] {
                out.push((0xE0 | (unit >> 12)) as u8);
                out.push((0x80 | ((unit >> 6) & 0x3F)) as u8);
                out.push((0x80 | (unit & 0x3F)) as u8);
            }
        }
    }
    out
}

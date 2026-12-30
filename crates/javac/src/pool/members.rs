use super::{ConstantPool, CpEntry};

impl ConstantPool {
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

    pub(crate) fn methodref_unique(&mut self, owner: &str, name: &str, descriptor: &str) -> u16 {
        let index = self.next_index();
        self.entries.push(Some(CpEntry::Methodref(0, 0)));
        let class_index = self.ensure_class_slot(owner);
        let nat_index = self.ensure_name_and_type_slot(name, descriptor);
        self.fill_class(owner, class_index);
        self.fill_name_and_type(name, descriptor, nat_index);
        self.entries[(index - 1) as usize] = Some(CpEntry::Methodref(class_index, nat_index));
        index
    }

    pub(crate) fn interface_methodref_unique(
        &mut self,
        owner: &str,
        name: &str,
        descriptor: &str,
    ) -> u16 {
        let index = self.next_index();
        self.entries.push(Some(CpEntry::InterfaceMethodref(0, 0)));
        let class_index = self.ensure_class_slot(owner);
        let nat_index = self.ensure_name_and_type_slot(name, descriptor);
        self.fill_class(owner, class_index);
        self.fill_name_and_type(name, descriptor, nat_index);
        self.entries[(index - 1) as usize] =
            Some(CpEntry::InterfaceMethodref(class_index, nat_index));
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
}

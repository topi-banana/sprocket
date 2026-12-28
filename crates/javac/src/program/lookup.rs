use super::*;

impl Program {
    pub(crate) fn classes_slice(&self) -> &[ClassDecl] {
        &self.classes
    }
    pub(crate) fn top_root(&self, internal: &str) -> String {
        self.roots
            .get(internal)
            .cloned()
            .unwrap_or_else(|| internal.to_string())
    }
    pub(crate) fn is_enum_type(&self, internal: &str) -> bool {
        if let Some(class) = self.class_by_internal(internal) {
            return class.flags & ACC_ENUM != 0;
        }
        crate::jdk_lookup::class_info(internal)
            .is_some_and(|info| info.super_name == "java/lang/Enum")
    }
    pub(crate) fn class_by_internal_mut(&mut self, name: &str) -> Option<&mut ClassDecl> {
        let position = *self.index.get(name)?;
        self.classes.get_mut(position)
    }
    pub(crate) fn class_by_internal(&self, name: &str) -> Option<&ClassDecl> {
        self.index
            .get(name)
            .map(|&position| &self.classes[position])
    }
    pub(crate) fn class_by_name(&self, name: &str) -> Option<&ClassDecl> {
        if let Some(class) = self.class_by_internal(name) {
            return Some(class);
        }
        self.classes.iter().find(|class| class.name == name)
    }
    pub(crate) fn resolve_field(&self, class_name: &str, field_name: &str) -> Option<FieldInfo> {
        let mut current = Some(class_name.to_string());
        let mut guard = 0;
        while let Some(name) = current {
            guard += 1;
            if guard > 32 {
                break;
            }
            let class = self.class_by_internal(&name)?;
            if let Some(field) = class.fields.iter().find(|field| field.name == field_name) {
                return Some(FieldInfo {
                    owner: class.internal_name.clone(),
                    name: field.name.clone(),
                    ty: field.ty.clone(),
                    flags: field.flags,
                    constant: field.constant.clone(),
                });
            }
            current = Some(class.super_name.clone());
        }
        None
    }
    pub(crate) fn resolve_method(
        &self,
        class_name: &str,
        method_name: &str,
        args: &[JType],
    ) -> Option<MethodInfo> {
        self.resolve_method_for(class_name, method_name, args, None)
    }
    pub(crate) fn resolve_method_for(
        &self,
        class_name: &str,
        method_name: &str,
        args: &[JType],
        caller: Option<&str>,
    ) -> Option<MethodInfo> {
        self.resolve_method_for_with_flag(class_name, method_name, args, caller, false)
    }
    pub(crate) fn resolve_method_for_parameterized(
        &self,
        class_name: &str,
        method_name: &str,
        args: &[JType],
        caller: Option<&str>,
        prefer_parameterized: bool,
    ) -> Option<MethodInfo> {
        self.resolve_method_for_with_flag(
            class_name,
            method_name,
            args,
            caller,
            prefer_parameterized,
        )
    }
    fn resolve_method_for_with_flag(
        &self,
        class_name: &str,
        method_name: &str,
        args: &[JType],
        caller: Option<&str>,
        prefer_parameterized: bool,
    ) -> Option<MethodInfo> {
        let mut queue: Vec<String> = alloc::vec![class_name.to_string()];
        let mut visited: Vec<String> = Vec::new();
        let mut class_methods: Vec<&MethodDecl> = Vec::new();
        let mut interface_methods: Vec<&MethodDecl> = Vec::new();
        while let Some(name) = queue.pop() {
            if visited.contains(&name) {
                continue;
            }
            visited.push(name.clone());
            let Some(class) = self.class_by_internal(&name) else {
                continue;
            };
            let is_start_class = name == class_name;
            let class_is_interface = class.flags & ACC_INTERFACE != 0;
            let bucket = if class_is_interface {
                &mut interface_methods
            } else {
                &mut class_methods
            };
            for method in &class.methods {
                let private_inaccessible = method.flags & ACC_PRIVATE != 0
                    && caller.is_some_and(|caller_class| {
                        caller_class != name && self.top_root(caller_class) != self.top_root(&name)
                    });
                if !method.is_constructor
                    && method.bridge.is_none()
                    && method.name == method_name
                    && !private_inaccessible
                    && (is_start_class || method.flags & ACC_PRIVATE == 0)
                    && !(!is_start_class
                        && (class_is_interface || class.flags & ACC_INTERFACE != 0)
                        && method.flags & ACC_STATIC != 0)
                    && !bucket.iter().any(|existing| {
                        existing.name == method.name && existing.descriptor == method.descriptor
                    })
                {
                    bucket.push(method);
                }
            }
            for interface in class.interfaces.iter().rev() {
                queue.push(interface.clone());
            }
            if class.super_name != "java/lang/Object" {
                queue.push(class.super_name.clone());
            }
        }
        let mut methods = class_methods.clone();
        for interface_method in interface_methods {
            let superseded = class_methods.iter().any(|class_method| {
                class_method_overrides_interface(class_method, interface_method, &self.classes)
            });
            if !superseded {
                methods.push(interface_method);
            }
        }
        if methods.is_empty() {
            return None;
        }
        if prefer_parameterized {
            let param_prefix = |descriptor: &str| {
                descriptor
                    .find(')')
                    .map_or(descriptor, |end| &descriptor[..=end])
                    .to_string()
            };
            let signature_params_generic = |method: &MethodDecl| {
                method.signature.as_deref().is_some_and(|signature| {
                    let end = signature.find(')').unwrap_or(signature.len());
                    signature[..end].contains('<')
                })
            };
            let preferred: Vec<&MethodDecl> = methods
                .iter()
                .copied()
                .filter(|method| {
                    method.signature.is_some()
                        || !methods.iter().any(|other| {
                            other.name == method.name
                                && signature_params_generic(other)
                                && param_prefix(&other.descriptor)
                                    == param_prefix(&method.descriptor)
                        })
                })
                .collect();
            if !preferred.is_empty() {
                methods = preferred;
            }
        }
        pick_overload_from(
            &methods,
            class_name,
            method_name,
            args,
            false,
            &self.classes,
        )
    }
    pub(crate) fn resolve_constructor(
        &self,
        class_name: &str,
        args: &[JType],
    ) -> Option<MethodInfo> {
        let class = self.class_by_internal(class_name)?;
        pick_overload(
            &class.internal_name,
            class,
            "<init>",
            args,
            true,
            &self.classes,
        )
    }
}

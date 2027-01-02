use super::*;

impl Program {
    pub(crate) fn is_assignable(&self, from: &JType, to: &JType) -> bool {
        if from == to {
            return true;
        }
        if matches!(from, JType::Null) && to.is_reference() {
            return true;
        }
        match (from, to) {
            (
                JType::Byte,
                JType::Short | JType::Int | JType::Long | JType::Float | JType::Double,
            )
            | (JType::Short, JType::Int | JType::Long | JType::Float | JType::Double)
            | (JType::Char, JType::Int | JType::Long | JType::Float | JType::Double)
            | (JType::Int, JType::Long | JType::Float | JType::Double)
            | (JType::Long, JType::Float | JType::Double)
            | (JType::Float, JType::Double) => true,
            (JType::Object(_), JType::Object(_)) => is_subtype(from, to, &self.classes),
            (JType::Array(_), JType::Object(name)) => {
                name == "java/lang/Object"
                    || name == "java/lang/Cloneable"
                    || name == "java/io/Serializable"
            }
            (JType::Array(a), JType::Array(b)) => self.is_assignable(a, b),
            _ => false,
        }
    }
    pub(crate) fn new(mut classes: Vec<ClassDecl>) -> Self {
        propagate_constants(&mut classes);
        resolve_annotation_constants(&mut classes);
        assign_captured_vars(&mut classes);
        assign_expr_site_ids(&mut classes);
        let needs = analyze_outer_field_needs(&classes);
        let needed_by_class: Vec<bool> = classes
            .iter()
            .zip(needs)
            .map(|(class, needed)| class.outer_field.is_some() && needed)
            .collect();
        for (class, needs_field) in classes.iter_mut().zip(needed_by_class) {
            class.needs_outer_field = needs_field;
            if !needs_field {
                if let Some(outer_field) = class.outer_field.clone() {
                    class
                        .fields
                        .retain(|field| !(field.name == outer_field && field.flags & 0x1000 != 0));
                }
            }
        }
        let bridges: Vec<Vec<MethodDecl>> = classes
            .iter()
            .map(|class| compute_bridges(class, &classes))
            .collect();
        for (class, bridge_methods) in classes.iter_mut().zip(bridges) {
            class.methods.extend(bridge_methods);
        }
        let mut index = BTreeMap::new();
        for (position, class) in classes.iter().enumerate() {
            index.insert(class.internal_name.clone(), position);
            index.entry(class.name.clone()).or_insert(position);
        }
        let mut parent_of: BTreeMap<String, Option<String>> = BTreeMap::new();
        for class in &classes {
            parent_of.insert(class.internal_name.clone(), class.outer.clone());
        }
        let mut roots = BTreeMap::new();
        for class in &classes {
            let mut current = class.internal_name.clone();
            let mut guard = 0;
            while guard < 64 {
                guard += 1;
                match parent_of.get(&current).cloned().flatten() {
                    Some(parent) => current = parent,
                    None => break,
                }
            }
            roots.insert(class.internal_name.clone(), current);
        }
        let mut program = Self {
            classes,
            index,
            roots,
            enum_switches: RefCell::new(BTreeMap::new()),
            qualified_super_accessors: BTreeMap::new(),
        };
        program.generate_qualified_super_accessors();
        program
    }
    pub(crate) fn class_name_for(&self, class: &ClassDecl, name: &str) -> Option<String> {
        if let Some(found) = self.class_by_name(name) {
            return Some(found.internal_name.clone());
        }
        sprocket_semantic::model::resolve_type_name(
            &class.imports,
            &class.wildcard_imports,
            &class.package,
            &class.declared,
            name,
        )
    }
    pub(crate) fn qualified_super_parts(&self, target_name: &str) -> Option<(String, String)> {
        let target = self.class_by_name(target_name)?;
        let target_internal = target.internal_name.clone();
        let lookup = if target.flags & ACC_INTERFACE != 0 {
            target_internal.clone()
        } else {
            target.super_name.clone()
        };
        Some((target_internal, lookup))
    }
    pub(crate) fn accessor_method_info(
        &self,
        lookup: &str,
        name: &str,
        arg_count: usize,
    ) -> Option<(String, String, Vec<JType>, JType, bool)> {
        let mut queue: Vec<String> = alloc::vec![lookup.to_string()];
        let mut visited: Vec<String> = Vec::new();
        while let Some(current) = queue.pop() {
            if visited.contains(&current) {
                continue;
            }
            visited.push(current.clone());
            if let Some(class) = self.class_by_internal(&current) {
                for method in &class.methods {
                    if !method.is_constructor
                        && method.name == name
                        && method.params.len() == arg_count
                    {
                        return Some((
                            current.clone(),
                            method.descriptor.clone(),
                            method.params.iter().map(|p| p.ty.clone()).collect(),
                            method.return_ty.clone(),
                            method.flags & ACC_STATIC != 0,
                        ));
                    }
                }
                for interface in class.interfaces.iter().rev() {
                    queue.push(interface.clone());
                }
                if class.super_name != "java/lang/Object" {
                    queue.push(class.super_name.clone());
                }
            } else if let Some(info) = sprocket_jdk::class_info(&current) {
                for sig in sprocket_jdk::methods_named(&current, name) {
                    let params = jtypes_from_descriptor(sig.params);
                    if params.len() == arg_count {
                        let descriptor = format!("({}){}", sig.params, sig.ret);
                        let return_ty = jtype_from_descriptor(sig.ret);
                        return Some((
                            current.clone(),
                            descriptor,
                            params,
                            return_ty,
                            sig.is_static,
                        ));
                    }
                }
                for interface in info.interfaces.iter().rev() {
                    queue.push((*interface).to_string());
                }
                if !info.super_name.is_empty() {
                    queue.push(info.super_name.to_string());
                }
            }
        }
        None
    }
}

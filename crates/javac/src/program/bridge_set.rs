use super::*;

pub(crate) fn compute_bridges(class: &ClassDecl, classes: &[ClassDecl]) -> Vec<MethodDecl> {
    let is_interface = class.flags & ACC_INTERFACE != 0;
    let mut super_methods: Vec<MethodDecl> = Vec::new();
    let mut superclasses: Vec<ClassDecl> = Vec::new();
    let mut current = class.super_name.clone();
    let mut guard = 0;
    let mut extra_interfaces: Vec<String> = Vec::new();
    while current != "java/lang/Object" && guard < 32 {
        guard += 1;
        if let Some(parent) = find_class(classes, &current) {
            superclasses.push(parent.clone());
            extra_interfaces.extend(parent.interfaces.iter().cloned());
            for method in &parent.methods {
                if !method.is_constructor && method.flags & ACC_STATIC == 0 {
                    super_methods.push(method.clone());
                }
            }
            current = parent.super_name.clone();
        } else if let Some(info) = crate::jdk_lookup::class_info(&current) {
            extra_interfaces.extend(info.interfaces.iter().map(|value| (*value).to_string()));
            for sig in crate::jdk_lookup::methods_of(&current) {
                if sig.name != "<init>" && !sig.is_static {
                    super_methods.push(jdk_method_decl(sig));
                }
            }
            current = info.super_name.to_string();
        } else {
            break;
        }
    }
    let mut interfaces: Vec<String> = Vec::new();
    let mut cursor = Some(class.clone());
    let mut visited_classes = Vec::new();
    while let Some(entry) = cursor {
        if visited_classes.contains(&entry.internal_name) {
            break;
        }
        visited_classes.push(entry.internal_name.clone());
        interfaces.extend(entry.interfaces.iter().cloned());
        cursor = find_class(classes, &entry.super_name).cloned();
    }
    interfaces.extend(extra_interfaces);
    let mut interface_methods = Vec::new();
    let mut visited_interfaces = Vec::new();
    for interface in &interfaces {
        collect_interface_methods(
            interface,
            classes,
            &mut interface_methods,
            &mut visited_interfaces,
        );
    }
    let mut abstract_super_methods: Vec<MethodDecl> = Vec::new();
    for parent in &superclasses {
        for method in &parent.methods {
            if !method.is_constructor
                && method.flags & ACC_STATIC == 0
                && method.flags & 0x0400 != 0
            {
                abstract_super_methods.push(method.clone());
            }
        }
    }
    let mut seen: Vec<(String, String)> = Vec::new();
    let mut declared_groups: Vec<Vec<MethodDecl>> = Vec::new();
    let mut inherited_bridges: Vec<MethodDecl> = Vec::new();
    let declared: Vec<MethodDecl> = class
        .methods
        .iter()
        .filter(|method| !method.is_constructor && method.bridge.is_none())
        .cloned()
        .collect();
    for target in &declared {
        let mut group = Vec::new();
        for super_method in super_methods.iter().chain(interface_methods.iter()) {
            if super_method.descriptor == target.descriptor {
                continue;
            }
            if method_compatible(super_method, target, classes) {
                let key = (super_method.name.clone(), super_method.descriptor.clone());
                if !seen.contains(&key) {
                    seen.push(key);
                    group.push(make_bridge(
                        class,
                        super_method,
                        target,
                        class.internal_name.clone(),
                        false,
                        classes,
                    ));
                }
            }
        }
        if !group.is_empty() {
            declared_groups.push(group);
        }
    }
    for super_method in &interface_methods {
        if is_interface || class.flags & 0x0400 != 0 {
            continue;
        }
        if super_method.flags & 0x0400 == 0 {
            continue;
        }
        let already = class.methods.iter().any(|method| {
            method.name == super_method.name && method.descriptor == super_method.descriptor
        });
        if already {
            continue;
        }
        let satisfied_by_super = superclasses
            .iter()
            .any(|parent| superclass_satisfies(parent, super_method, classes));
        if satisfied_by_super {
            continue;
        }
        let mut current = class.super_name.clone();
        let mut guard = 0;
        while current != "java/lang/Object" && guard < 32 {
            guard += 1;
            let Some(parent) = find_class(classes, &current) else {
                break;
            };
            for candidate in &parent.methods {
                if method_compatible_inherited(super_method, candidate, classes) {
                    let key = (super_method.name.clone(), super_method.descriptor.clone());
                    if !seen.contains(&key) {
                        seen.push(key.clone());
                        let generic_super_arg = class.signature.as_ref().is_some_and(|sig| {
                            sig.contains(&format!("L{}<", parent.internal_name))
                        });
                        if generic_super_arg
                            && candidate.flags & ACC_FINAL == 0
                            && candidate.descriptor != super_method.descriptor
                        {
                            let extra_key = (candidate.name.clone(), candidate.descriptor.clone());
                            if !seen.contains(&extra_key) {
                                seen.push(extra_key);
                                inherited_bridges.push(make_bridge(
                                    class,
                                    candidate,
                                    candidate,
                                    parent.internal_name.clone(),
                                    true,
                                    classes,
                                ));
                            }
                        }
                        inherited_bridges.push(make_bridge(
                            class,
                            super_method,
                            candidate,
                            parent.internal_name.clone(),
                            true,
                            classes,
                        ));
                    }
                }
            }
            current = parent.super_name.clone();
        }
    }
    for super_method in &abstract_super_methods {
        if is_interface || class.flags & 0x0400 != 0 {
            continue;
        }
        let class_declares = class.methods.iter().any(|method| {
            method.name == super_method.name && method.descriptor == super_method.descriptor
        });
        if class_declares {
            continue;
        }
        let concrete_already = superclasses.iter().any(|parent| {
            parent.methods.iter().any(|method| {
                method.name == super_method.name
                    && method.descriptor == super_method.descriptor
                    && method.flags & 0x0400 == 0
            })
        });
        if concrete_already {
            continue;
        }
        let mut generated = false;
        for parent in &superclasses {
            for candidate in &parent.methods {
                if candidate.flags & 0x0400 != 0 || candidate.is_constructor {
                    continue;
                }
                if method_compatible_inherited(super_method, candidate, classes) {
                    let key = (super_method.name.clone(), super_method.descriptor.clone());
                    if !seen.contains(&key) {
                        seen.push(key);
                        inherited_bridges.push(make_bridge(
                            class,
                            super_method,
                            candidate,
                            parent.internal_name.clone(),
                            true,
                            classes,
                        ));
                        generated = true;
                    }
                }
            }
            if generated {
                break;
            }
        }
    }
    let mut result: Vec<MethodDecl> = Vec::new();
    for group in declared_groups.into_iter().rev() {
        result.extend(group);
    }
    result.extend(inherited_bridges);
    if class.flags & 0x0001 != 0
        && let Some(parent) = find_class(classes, &class.super_name)
        && parent.flags & 0x0001 == 0
    {
        for method in &parent.methods {
            if method.is_constructor
                || method.flags & (ACC_STATIC | ACC_PRIVATE) != 0
                || method.flags & 0x0001 == 0
                || method.flags & 0x0400 != 0
                || method.flags & ACC_FINAL != 0
                || method.flags & ACC_SYNTHETIC != 0
            {
                continue;
            }
            if class.methods.iter().chain(result.iter()).any(|existing| {
                existing.name == method.name && existing.descriptor == method.descriptor
            }) {
                continue;
            }
            result.push(make_accessibility_bridge(
                class,
                method,
                parent.internal_name.clone(),
            ));
        }
    }
    result
}

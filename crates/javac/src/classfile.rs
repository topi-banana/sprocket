use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::CompileOptions;
use crate::codegen::{BootstrapMethod, CompiledMethod, MethodGen, StackMapFrame, VType};
use crate::model::{
    ACC_ABSTRACT, ACC_NATIVE, ACC_STATIC, AnnotationDecl, AnnotationValue, ClassDecl, ConstValue,
    MethodDecl,
};
use crate::pool::{ConstantPool, CpEntry, push_u2, push_u4};
use crate::program::Program;

const STRING_CONCAT_DESCRIPTOR: &str = "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/invoke/CallSite;";

#[derive(Debug, Clone)]
struct InnerEntry {
    internal: String,
    outer: Option<String>,
    inner_name: Option<String>,
    flags: u16,
}

struct InnerBuilder {
    entries: Vec<InnerEntry>,
    seen: Vec<String>,
}

impl InnerBuilder {
    fn new() -> Self {
        Self {
            entries: Vec::new(),
            seen: Vec::new(),
        }
    }

    fn add_name(&mut self, program: &Program, name: &str) {
        if name.is_empty() || name.starts_with('[') || self.seen.iter().any(|item| item == name) {
            return;
        }
        let (outer_chain, outer, inner_name, flags) = if let Some(class) =
            program.class_by_internal(name)
        {
            if class.inner_name.is_none() {
                return;
            }
            let outer_chain = if class.is_local {
                class
                    .enclosing_method
                    .as_ref()
                    .map(|(owner, _, _)| owner.clone())
                    .filter(|owner| !owner.is_empty() && owner != name)
            } else {
                class
                    .outer
                    .clone()
                    .filter(|outer| !outer.is_empty() && outer != name)
            };
            let outer = if class.is_local {
                None
            } else {
                class.outer.clone()
            };
            (
                outer_chain,
                outer,
                class.inner_name.clone(),
                class.inner_flags,
            )
        } else if let Some(info) = crate::jdk_lookup::class_info(name) {
            if info.inner_name.is_empty() && info.inner_outer.is_empty() && info.inner_flags == 0 {
                return;
            }
            let outer_chain = if info.inner_outer.is_empty() {
                None
            } else {
                Some(info.inner_outer.to_string())
            };
            let outer = outer_chain.clone();
            let inner_name = if info.inner_name.is_empty() {
                None
            } else {
                Some(info.inner_name.to_string())
            };
            (outer_chain, outer, inner_name, info.inner_flags)
        } else {
            return;
        };
        if let Some(outer_name) = outer_chain {
            self.add_name(program, &outer_name);
        }
        if self.seen.iter().any(|item| item == name) {
            return;
        }
        self.seen.push(name.to_string());
        self.entries.push(InnerEntry {
            internal: name.to_string(),
            outer,
            inner_name,
            flags,
        });
    }

    fn add_signature(&mut self, program: &Program, signature: &str) {
        let mut names = Vec::new();
        signature_class_names(signature, &mut names);
        for name in names {
            self.add_name(program, &name);
        }
    }

    fn add_descriptor(&mut self, program: &Program, descriptor: &str) {
        let mut names = Vec::new();
        signature_class_names(descriptor, &mut names);
        for name in names {
            self.add_name(program, &name);
        }
    }

    fn add_cp_since(&mut self, program: &Program, pool: &ConstantPool, scan: &mut usize) {
        let entries = pool.entries();
        for entry in entries.iter().skip(*scan) {
            match entry {
                Some(CpEntry::Class(name_index)) => {
                    if let Some(name) = pool.utf8_at(*name_index) {
                        let name = name.to_string();
                        self.add_name(program, &name);
                    }
                }
                Some(CpEntry::NameAndType(_, descriptor_index)) => {
                    if let Some(descriptor) = pool.utf8_at(*descriptor_index) {
                        let descriptor = descriptor.to_string();
                        self.add_descriptor(program, &descriptor);
                    }
                }
                _ => {}
            }
        }
        *scan = entries.len();
    }

    fn write_entries(
        &self,
        pool: &mut ConstantPool,
        class_attributes: &mut Vec<u8>,
        count: &mut u16,
    ) {
        if self.entries.is_empty() {
            return;
        }
        let name = pool.utf8("InnerClasses");
        let entries: Vec<(u16, u16, u16, u16)> = self
            .entries
            .iter()
            .map(|entry| {
                let inner = pool.class(&entry.internal);
                let outer = entry.outer.as_deref().map_or(0, |outer| pool.class(outer));
                let inner_name = entry.inner_name.as_deref().map_or(0, |inner| {
                    if inner.is_empty() {
                        0
                    } else {
                        pool.utf8(inner)
                    }
                });
                (inner, outer, inner_name, entry.flags)
            })
            .collect();
        let mut body = Vec::new();
        push_u2(&mut body, entries.len() as u16);
        for (inner, outer, inner_name, flags) in entries {
            push_u2(&mut body, inner);
            push_u2(&mut body, outer);
            push_u2(&mut body, inner_name);
            push_u2(&mut body, flags);
        }
        push_u2(class_attributes, name);
        push_u4(class_attributes, body.len() as u32);
        class_attributes.extend_from_slice(&body);
        *count += 1;
    }
}

pub(crate) fn compile_class(
    program: &Program,
    class: &ClassDecl,
    options: &CompileOptions,
) -> Vec<u8> {
    let mut pool = ConstantPool::new();
    let mut bootstraps: Vec<BootstrapMethod> = Vec::new();
    let constant_refs = crate::codegen::collect_constant_refs(program, class);
    for name in constant_refs.iter().rev() {
        pool.class(name);
    }
    let mut compiled_methods: Vec<CompiledMethod> = Vec::new();
    let is_enum = class.flags & crate::model::ACC_ENUM != 0;
    if is_enum {
        // Match javac's constant pool creation order for lowered enum methods.
        let mut slots: Vec<Option<CompiledMethod>> = vec![None; class.methods.len()];
        let mut order: Vec<usize> = Vec::new();
        for wanted in [3u8, 1u8, 2u8] {
            if let Some(index) = class
                .methods
                .iter()
                .position(|m| m.enum_synthetic == wanted)
            {
                order.push(index);
            }
        }
        for (index, method) in class.methods.iter().enumerate() {
            if method.enum_synthetic == 0 {
                order.push(index);
            }
        }
        for index in order {
            slots[index] = Some(MethodGen::compile(
                program,
                class,
                &class.methods[index],
                &mut pool,
                &mut bootstraps,
            ));
        }
        for method in slots.into_iter().flatten() {
            compiled_methods.push(method);
        }
    } else {
        // Qualified-super accessors are lowered into the target class before
        // its body is generated, so populate their constant pool entries first
        // while preserving the classfile method ordering of `class.methods`.
        let mut slots: Vec<Option<CompiledMethod>> = vec![None; class.methods.len()];
        for index in (0..class.methods.len()).rev() {
            let method = &class.methods[index];
            if method.accessor.is_some() {
                slots[index] = Some(MethodGen::compile(
                    program,
                    class,
                    method,
                    &mut pool,
                    &mut bootstraps,
                ));
            }
        }
        for (index, method) in class.methods.iter().enumerate() {
            if slots[index].is_none() {
                slots[index] = Some(MethodGen::compile(
                    program,
                    class,
                    method,
                    &mut pool,
                    &mut bootstraps,
                ));
            }
        }
        for method in slots.into_iter().flatten() {
            compiled_methods.push(method);
        }
    }
    if !class.enum_switch_maps.is_empty() {
        compiled_methods.push(crate::codegen::compile_switch_maps_method(class, &mut pool));
    } else if !class.static_init.is_empty() || is_enum || class.has_assertions {
        let clinit = MethodDecl {
            name: "<clinit>".into(),
            flags: ACC_STATIC,
            return_ty: crate::model::JType::Void,
            params: Vec::new(),
            body: None,
            line: class.line,
            closing_line: class.line,
            is_constructor: false,
            synthetic_default: false,
            descriptor: "()V".into(),
            signature: None,
            throws: Vec::new(),
            annotations: Vec::new(),
            invisible_annotations: Vec::new(),
            deprecated: false,
            annotation_default: None,
            enum_synthetic: 0,
            bridge: None,
            accessor: None,
        };
        compiled_methods.push(MethodGen::compile(
            program,
            class,
            &clinit,
            &mut pool,
            &mut bootstraps,
        ));
    }

    // Header constants.
    let this_class = pool.class(&class.internal_name);
    let super_class = pool.class(&class.super_name);
    let interface_indices: Vec<u16> = class
        .interfaces
        .iter()
        .map(|interface| pool.class(interface))
        .collect();

    let mut inner_builder = InnerBuilder::new();
    let mut cp_scan = 0usize;
    inner_builder.add_cp_since(program, &pool, &mut cp_scan);
    {
        let mut helper_children: Vec<String> = Vec::new();
        let mut member_children: Vec<String> = Vec::new();
        let mut local_children: Vec<String> = Vec::new();
        for entry in &program.classes {
            if entry.outer.as_deref() == Some(class.internal_name.as_str())
                || entry
                    .enclosing_method
                    .as_ref()
                    .is_some_and(|(owner, _, _)| owner == &class.internal_name)
            {
                if entry.is_local {
                    if entry.inner_name.as_deref() == Some("") {
                        helper_children.push(entry.internal_name.clone());
                    } else {
                        local_children.push(entry.internal_name.clone());
                    }
                } else {
                    member_children.push(entry.internal_name.clone());
                }
            }
        }
        member_children.reverse();
        local_children.reverse();
        for name in helper_children
            .into_iter()
            .chain(member_children)
            .chain(local_children)
        {
            inner_builder.add_name(program, &name);
        }
    }

    // Fields.
    let mut fields_bytes = Vec::new();
    push_u2(&mut fields_bytes, class.fields.len() as u16);
    for field in &class.fields {
        let name_index = pool.utf8(&field.name);
        let descriptor = field.ty.descriptor();
        inner_builder.add_descriptor(program, &descriptor);
        let descriptor_index = pool.utf8(&descriptor);
        let mut attributes = Vec::new();
        let mut attribute_count = 0u16;
        if let Some(constant) = &field.constant {
            let attribute_name = pool.utf8("ConstantValue");
            let value_index = match constant {
                ConstValue::Integer(value) => pool.integer(*value),
                ConstValue::Long(value) => pool.long(*value),
                ConstValue::Float(bits) => pool.float(*bits),
                ConstValue::Double(bits) => pool.double(*bits),
                ConstValue::String(value) => pool.string(value),
            };
            push_u2(&mut attributes, attribute_name);
            push_u4(&mut attributes, 2);
            push_u2(&mut attributes, value_index);
            attribute_count += 1;
        }
        if field.deprecated {
            let attribute_name = pool.utf8("Deprecated");
            push_u2(&mut attributes, attribute_name);
            push_u4(&mut attributes, 0);
            attribute_count += 1;
        }
        if let Some(signature) = &field.signature {
            inner_builder.add_signature(program, signature);
            let attribute_name = pool.utf8("Signature");
            let signature_index = pool.utf8(signature);
            push_u2(&mut attributes, attribute_name);
            push_u4(&mut attributes, 2);
            push_u2(&mut attributes, signature_index);
            attribute_count += 1;
        }
        add_annotation_inner_names(
            &mut inner_builder,
            program,
            &field.annotations,
            &field.invisible_annotations,
        );
        annotation_attributes(
            &mut pool,
            &mut attributes,
            &mut attribute_count,
            &field.annotations,
            &field.invisible_annotations,
        );
        push_u2(&mut fields_bytes, field.flags);
        push_u2(&mut fields_bytes, name_index);
        push_u2(&mut fields_bytes, descriptor_index);
        push_u2(&mut fields_bytes, attribute_count);
        fields_bytes.extend_from_slice(&attributes);
    }

    // Methods.
    let mut methods_bytes = Vec::new();
    push_u2(&mut methods_bytes, compiled_methods.len() as u16);
    for method in &compiled_methods {
        let name_index = pool.utf8(&method.name);
        inner_builder.add_descriptor(program, &method.descriptor);
        let descriptor_index = pool.utf8(&method.descriptor);
        let mut attributes = Vec::new();
        let mut attribute_count = 0u16;
        let no_code = method.flags & (ACC_ABSTRACT | ACC_NATIVE) != 0;
        if !no_code {
            let code_attribute_name = pool.utf8("Code");
            let mut code_attributes = Vec::new();
            let mut code_attribute_count = 0u16;
            if !method.line_table.is_empty() {
                let name = pool.utf8("LineNumberTable");
                let mut body = Vec::new();
                push_u2(&mut body, method.line_table.len() as u16);
                for &(pc, line) in &method.line_table {
                    push_u2(&mut body, pc);
                    push_u2(&mut body, line);
                }
                push_u2(&mut code_attributes, name);
                push_u4(&mut code_attributes, body.len() as u32);
                code_attributes.extend_from_slice(&body);
                code_attribute_count += 1;
            }
            if options.debug_info && !method.local_vars.is_empty() {
                let name = pool.utf8("LocalVariableTable");
                let mut body = Vec::new();
                push_u2(&mut body, method.local_vars.len() as u16);
                for local in &method.local_vars {
                    let local_name = pool.utf8(&local.name);
                    let local_desc = pool.utf8(&local.descriptor);
                    push_u2(&mut body, local.start);
                    push_u2(&mut body, local.length);
                    push_u2(&mut body, local_name);
                    push_u2(&mut body, local_desc);
                    push_u2(&mut body, local.slot);
                }
                push_u2(&mut code_attributes, name);
                push_u4(&mut code_attributes, body.len() as u32);
                code_attributes.extend_from_slice(&body);
                code_attribute_count += 1;
            }
            if !method.frames.is_empty() {
                let name = pool.utf8("StackMapTable");
                let body = write_stack_map_table(&mut pool, method);
                inner_builder.add_cp_since(program, &pool, &mut cp_scan);
                push_u2(&mut code_attributes, name);
                push_u4(&mut code_attributes, body.len() as u32);
                code_attributes.extend_from_slice(&body);
                code_attribute_count += 1;
            }
            let mut code_body = Vec::new();
            push_u2(&mut code_body, method.max_stack);
            push_u2(&mut code_body, method.max_locals);
            push_u4(&mut code_body, method.code.len() as u32);
            code_body.extend_from_slice(&method.code);
            push_u2(&mut code_body, method.exception_table.len() as u16);
            for &(start, end, handler, catch_type) in &method.exception_table {
                push_u2(&mut code_body, start);
                push_u2(&mut code_body, end);
                push_u2(&mut code_body, handler);
                push_u2(&mut code_body, catch_type);
            }
            push_u2(&mut code_body, code_attribute_count);
            code_body.extend_from_slice(&code_attributes);
            push_u2(&mut attributes, code_attribute_name);
            push_u4(&mut attributes, code_body.len() as u32);
            attributes.extend_from_slice(&code_body);
            attribute_count += 1;
        }
        if !method.throws.is_empty() {
            let name = pool.utf8("Exceptions");
            let mut body = Vec::new();
            push_u2(&mut body, method.throws.len() as u16);
            for thrown in &method.throws {
                let class_index = pool.class(thrown);
                inner_builder.add_name(program, thrown);
                push_u2(&mut body, class_index);
            }
            inner_builder.add_cp_since(program, &pool, &mut cp_scan);
            push_u2(&mut attributes, name);
            push_u4(&mut attributes, body.len() as u32);
            attributes.extend_from_slice(&body);
            attribute_count += 1;
        }
        if let Some(default) = &method.annotation_default {
            let mut names = Vec::new();
            collect_annotation_value_names(default, &mut names);
            for name in names {
                inner_builder.add_name(program, &name);
            }
            let name = pool.utf8("AnnotationDefault");
            let value = encode_annotation_value(&mut pool, default);
            push_u2(&mut attributes, name);
            push_u4(&mut attributes, value.len() as u32);
            attributes.extend_from_slice(&value);
            attribute_count += 1;
        }
        let captured_tail = if method.name == "<init>" {
            program
                .class_by_internal(&class.internal_name)
                .map_or(0, |class| class.captured_vars.len())
        } else {
            0
        };
        let extra_len = method.param_synthetic.len().saturating_sub(captured_tail);
        let has_synthetic_param = method.param_synthetic[..extra_len]
            .iter()
            .any(|&value| value);
        if (options.parameters && !method.param_names.is_empty()) || has_synthetic_param {
            let name = pool.utf8("MethodParameters");
            let mut body = Vec::new();
            body.push(method.param_names.len() as u8);
            for (index, param) in method.param_names.iter().enumerate() {
                let synthetic = method.param_synthetic.get(index).copied().unwrap_or(false);
                if synthetic {
                    let stored = method
                        .param_synthetic_flags
                        .get(index)
                        .copied()
                        .unwrap_or(0);
                    push_u2(&mut body, 0);
                    push_u2(&mut body, if stored != 0 { stored } else { 0x8010 });
                } else if options.parameters {
                    let param_name = pool.utf8(param);
                    push_u2(&mut body, param_name);
                    push_u2(
                        &mut body,
                        method.param_flags.get(index).copied().unwrap_or(0),
                    );
                } else {
                    push_u2(&mut body, 0);
                    push_u2(
                        &mut body,
                        method.param_flags.get(index).copied().unwrap_or(0),
                    );
                }
            }
            push_u2(&mut attributes, name);
            push_u4(&mut attributes, body.len() as u32);
            attributes.extend_from_slice(&body);
            attribute_count += 1;
        }
        if method.deprecated {
            let name = pool.utf8("Deprecated");
            push_u2(&mut attributes, name);
            push_u4(&mut attributes, 0);
            attribute_count += 1;
        }
        if let Some(signature) = &method.signature {
            inner_builder.add_signature(program, signature);
            let name = pool.utf8("Signature");
            let signature_index = pool.utf8(signature);
            push_u2(&mut attributes, name);
            push_u4(&mut attributes, 2);
            push_u2(&mut attributes, signature_index);
            attribute_count += 1;
        }
        add_annotation_inner_names(
            &mut inner_builder,
            program,
            &method.annotations,
            &method.invisible_annotations,
        );
        annotation_attributes(
            &mut pool,
            &mut attributes,
            &mut attribute_count,
            &method.annotations,
            &method.invisible_annotations,
        );
        for annotations in method
            .param_annotations
            .iter()
            .chain(method.param_invisible_annotations.iter())
        {
            let mut names = Vec::new();
            annotation_class_names(annotations, &mut names);
            for name in names {
                inner_builder.add_name(program, &name);
            }
        }
        write_parameter_annotations(
            &mut pool,
            &mut attributes,
            &mut attribute_count,
            "RuntimeVisibleParameterAnnotations",
            &method.param_annotations,
        );
        write_parameter_annotations(
            &mut pool,
            &mut attributes,
            &mut attribute_count,
            "RuntimeInvisibleParameterAnnotations",
            &method.param_invisible_annotations,
        );
        push_u2(&mut methods_bytes, method.flags);
        push_u2(&mut methods_bytes, name_index);
        push_u2(&mut methods_bytes, descriptor_index);
        push_u2(&mut methods_bytes, attribute_count);
        methods_bytes.extend_from_slice(&attributes);
    }

    // Class attributes.
    let mut class_attributes = Vec::new();
    let mut class_attribute_count = 0u16;
    if let Some(signature) = &class.signature {
        inner_builder.add_signature(program, signature);
        let name = pool.utf8("Signature");
        let signature_index = pool.utf8(signature);
        push_u2(&mut class_attributes, name);
        push_u4(&mut class_attributes, 2);
        push_u2(&mut class_attributes, signature_index);
        class_attribute_count += 1;
    }
    {
        let name = pool.utf8("SourceFile");
        let source_file = pool.utf8(&class.source_file);
        push_u2(&mut class_attributes, name);
        push_u4(&mut class_attributes, 2);
        push_u2(&mut class_attributes, source_file);
        class_attribute_count += 1;
    }
    if class.deprecated {
        let name = pool.utf8("Deprecated");
        push_u2(&mut class_attributes, name);
        push_u4(&mut class_attributes, 0);
        class_attribute_count += 1;
    }
    add_annotation_inner_names(
        &mut inner_builder,
        program,
        &class.annotations,
        &class.invisible_annotations,
    );
    annotation_attributes(
        &mut pool,
        &mut class_attributes,
        &mut class_attribute_count,
        &class.annotations,
        &class.invisible_annotations,
    );
    if let Some((enclosing_class, method_name, method_desc)) = &class.enclosing_method {
        let name = pool.utf8("EnclosingMethod");
        let class_index = pool.class(enclosing_class);
        inner_builder.add_name(program, enclosing_class);
        let method_index = if method_name.is_empty() || method_desc.is_empty() {
            0
        } else {
            pool.name_and_type(method_name, method_desc)
        };
        push_u2(&mut class_attributes, name);
        push_u4(&mut class_attributes, 4);
        push_u2(&mut class_attributes, class_index);
        push_u2(&mut class_attributes, method_index);
        class_attribute_count += 1;
    }
    if !class.nest_members.is_empty() {
        let name = pool.utf8("NestMembers");
        let member_indices: Vec<u16> = class
            .nest_members
            .iter()
            .map(|member| {
                inner_builder.add_name(program, member);
                pool.class(member)
            })
            .collect();
        let mut body = Vec::new();
        push_u2(&mut body, member_indices.len() as u16);
        for index in member_indices {
            push_u2(&mut body, index);
        }
        push_u2(&mut class_attributes, name);
        push_u4(&mut class_attributes, body.len() as u32);
        class_attributes.extend_from_slice(&body);
        class_attribute_count += 1;
    }
    if let Some(host) = &class.nest_host {
        let name = pool.utf8("NestHost");
        let host_index = pool.class(host);
        inner_builder.add_name(program, host);
        push_u2(&mut class_attributes, name);
        push_u4(&mut class_attributes, 2);
        push_u2(&mut class_attributes, host_index);
        class_attribute_count += 1;
    }
    if !bootstraps.is_empty() {
        let name = pool.utf8("BootstrapMethods");
        let mut body = Vec::new();
        push_u2(&mut body, bootstraps.len() as u16);
        const TYPE_SWITCH_DESCRIPTOR: &str = "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;[Ljava/lang/Object;)Ljava/lang/invoke/CallSite;";
        let all_concat = bootstraps
            .iter()
            .all(|bootstrap| matches!(bootstrap, BootstrapMethod::StringConcat { .. }));
        if all_concat {
            let recipe_indices: Vec<u16> = bootstraps
                .iter()
                .map(|bootstrap| match bootstrap {
                    BootstrapMethod::StringConcat { recipe } => pool.string(recipe),
                    BootstrapMethod::TypeSwitch { .. } => 0,
                })
                .collect();
            let method_ref = pool.method_handle(
                6,
                "java/lang/invoke/StringConcatFactory",
                "makeConcatWithConstants",
                STRING_CONCAT_DESCRIPTOR,
            );
            for recipe_index in recipe_indices {
                push_u2(&mut body, method_ref);
                push_u2(&mut body, 1);
                push_u2(&mut body, recipe_index);
            }
        } else {
            let mut prepared: Vec<(u16, Vec<u16>)> = Vec::new();
            for bootstrap in bootstraps {
                match bootstrap {
                    BootstrapMethod::StringConcat { recipe } => {
                        let recipe_index = pool.string(&recipe);
                        let method_ref = pool.method_handle(
                            6,
                            "java/lang/invoke/StringConcatFactory",
                            "makeConcatWithConstants",
                            STRING_CONCAT_DESCRIPTOR,
                        );
                        prepared.push((method_ref, vec![recipe_index]));
                    }
                    BootstrapMethod::TypeSwitch { args } => {
                        let arg_indices: Vec<u16> =
                            args.iter().map(|arg| pool.string(arg)).collect();
                        let method_ref = pool.method_handle(
                            6,
                            "java/lang/runtime/SwitchBootstraps",
                            "typeSwitch",
                            TYPE_SWITCH_DESCRIPTOR,
                        );
                        prepared.push((method_ref, arg_indices));
                    }
                }
            }
            for (method_ref, arg_indices) in prepared {
                push_u2(&mut body, method_ref);
                push_u2(&mut body, arg_indices.len() as u16);
                for arg_index in arg_indices {
                    push_u2(&mut body, arg_index);
                }
            }
        }
        push_u2(&mut class_attributes, name);
        push_u4(&mut class_attributes, body.len() as u32);
        class_attributes.extend_from_slice(&body);
        class_attribute_count += 1;
        inner_builder.add_cp_since(program, &pool, &mut cp_scan);
    }
    inner_builder.add_cp_since(program, &pool, &mut cp_scan);
    inner_builder.write_entries(&mut pool, &mut class_attributes, &mut class_attribute_count);

    let mut out = Vec::new();
    out.extend_from_slice(&[0xca, 0xfe, 0xba, 0xbe]);
    push_u2(&mut out, 0); // minor version
    push_u2(&mut out, options.major_version());
    pool.write(&mut out);
    push_u2(&mut out, class.flags);
    push_u2(&mut out, this_class);
    push_u2(&mut out, super_class);
    push_u2(&mut out, interface_indices.len() as u16);
    for index in interface_indices {
        push_u2(&mut out, index);
    }
    out.extend_from_slice(&fields_bytes);
    out.extend_from_slice(&methods_bytes);
    push_u2(&mut out, class_attribute_count);
    out.extend_from_slice(&class_attributes);
    out
}

fn write_parameter_annotations(
    pool: &mut ConstantPool,
    attributes: &mut Vec<u8>,
    attribute_count: &mut u16,
    attribute_name: &str,
    params: &[Vec<AnnotationDecl>],
) {
    if !params.iter().any(|annotations| !annotations.is_empty()) {
        return;
    }
    let name = pool.utf8(attribute_name);
    let mut body = Vec::new();
    body.push(params.len() as u8);
    for param in params {
        push_u2(&mut body, param.len() as u16);
        for annotation in param {
            write_annotation(pool, annotation, &mut body);
        }
    }
    push_u2(attributes, name);
    push_u4(attributes, body.len() as u32);
    attributes.extend_from_slice(&body);
    *attribute_count += 1;
}

fn add_annotation_inner_names(
    inner_builder: &mut InnerBuilder,
    program: &Program,
    visible: &[AnnotationDecl],
    invisible: &[AnnotationDecl],
) {
    let mut names = Vec::new();
    annotation_class_names(visible, &mut names);
    annotation_class_names(invisible, &mut names);
    for name in names {
        inner_builder.add_name(program, &name);
    }
}

fn annotation_attributes(
    pool: &mut ConstantPool,
    attributes: &mut Vec<u8>,
    attribute_count: &mut u16,
    visible: &[AnnotationDecl],
    invisible: &[AnnotationDecl],
) {
    for (name_text, annotations) in [
        ("RuntimeVisibleAnnotations", visible),
        ("RuntimeInvisibleAnnotations", invisible),
    ] {
        if annotations.is_empty() {
            continue;
        }
        let name = pool.utf8(name_text);
        let mut body = Vec::new();
        push_u2(&mut body, annotations.len() as u16);
        for annotation in annotations {
            write_annotation(pool, annotation, &mut body);
        }
        push_u2(attributes, name);
        push_u4(attributes, body.len() as u32);
        attributes.extend_from_slice(&body);
        *attribute_count += 1;
    }
}

fn write_annotation(pool: &mut ConstantPool, annotation: &AnnotationDecl, out: &mut Vec<u8>) {
    let type_index = pool.utf8(&annotation.descriptor);
    push_u2(out, type_index);
    push_u2(out, annotation.values.len() as u16);
    for (name, value) in &annotation.values {
        let name_index = pool.utf8(name);
        push_u2(out, name_index);
        out.extend_from_slice(&encode_annotation_value(pool, value));
    }
}

fn encode_annotation_value(pool: &mut ConstantPool, value: &AnnotationValue) -> Vec<u8> {
    let mut out = Vec::new();
    match value {
        AnnotationValue::Int(value) => {
            out.push(b'I');
            push_u2(&mut out, pool.integer(*value));
        }
        AnnotationValue::Long(value) => {
            out.push(b'J');
            push_u2(&mut out, pool.long(*value));
        }
        AnnotationValue::Float(bits) => {
            out.push(b'F');
            push_u2(&mut out, pool.float(*bits));
        }
        AnnotationValue::Double(bits) => {
            out.push(b'D');
            push_u2(&mut out, pool.double(*bits));
        }
        AnnotationValue::Char(value) => {
            out.push(b'C');
            push_u2(&mut out, pool.integer(i32::from(*value)));
        }
        AnnotationValue::Bool(value) => {
            out.push(b'Z');
            push_u2(&mut out, pool.integer(i32::from(*value)));
        }
        AnnotationValue::String(value) => {
            out.push(b's');
            push_u2(&mut out, pool.utf8(value));
        }
        AnnotationValue::Class(descriptor) => {
            out.push(b'c');
            push_u2(&mut out, pool.utf8(descriptor));
        }
        AnnotationValue::Enum(type_descriptor, constant) => {
            out.push(b'e');
            push_u2(&mut out, pool.utf8(type_descriptor));
            push_u2(&mut out, pool.utf8(constant));
        }
        AnnotationValue::Annotation(annotation) => {
            out.push(b'@');
            write_annotation(pool, annotation, &mut out);
        }
        AnnotationValue::Array(values) => {
            out.push(b'[');
            push_u2(&mut out, values.len() as u16);
            for item in values {
                out.extend_from_slice(&encode_annotation_value(pool, item));
            }
        }
    }
    out
}

fn annotation_class_names(annotations: &[AnnotationDecl], out: &mut Vec<String>) {
    for annotation in annotations {
        if annotation.descriptor.starts_with('L') {
            out.push(
                annotation
                    .descriptor
                    .trim_start_matches('L')
                    .trim_end_matches(';')
                    .to_string(),
            );
        }
        for (_, value) in &annotation.values {
            collect_annotation_value_names(value, out);
        }
    }
}

fn collect_annotation_value_names(value: &AnnotationValue, out: &mut Vec<String>) {
    match value {
        AnnotationValue::Class(descriptor) => {
            if let Some(name) = descriptor
                .strip_prefix('L')
                .and_then(|text| text.strip_suffix(';'))
            {
                out.push(name.to_string());
            }
        }
        AnnotationValue::Enum(descriptor, _) => {
            if let Some(name) = descriptor
                .strip_prefix('L')
                .and_then(|text| text.strip_suffix(';'))
            {
                out.push(name.to_string());
            }
        }
        AnnotationValue::Annotation(annotation) => {
            annotation_class_names(core::slice::from_ref(annotation), out);
        }
        AnnotationValue::Array(values) => {
            for item in values {
                collect_annotation_value_names(item, out);
            }
        }
        _ => {}
    }
}

fn signature_class_names(signature: &str, out: &mut Vec<String>) {
    let bytes = signature.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'L' {
            index += 1;
            parse_signature_class(bytes, &mut index, out, "");
        } else {
            index += 1;
        }
    }
}

fn parse_signature_class(bytes: &[u8], index: &mut usize, out: &mut Vec<String>, prefix: &str) {
    let mut cumulative = prefix.to_string();
    loop {
        let start = *index;
        while *index < bytes.len() && !matches!(bytes[*index], b'<' | b'.' | b';') {
            *index += 1;
        }
        let segment = String::from_utf8_lossy(&bytes[start..*index]).into_owned();
        if cumulative.is_empty() {
            cumulative = segment;
        } else {
            cumulative.push('$');
            cumulative.push_str(&segment);
        }
        if !cumulative.is_empty() {
            out.push(cumulative.clone());
        }
        if *index < bytes.len() && bytes[*index] == b'<' {
            *index += 1;
            parse_signature_type_args(bytes, index, out);
        }
        if *index < bytes.len() && bytes[*index] == b'.' {
            *index += 1;
            continue;
        }
        if *index < bytes.len() && bytes[*index] == b';' {
            *index += 1;
        }
        break;
    }
}

fn parse_signature_type_args(bytes: &[u8], index: &mut usize, out: &mut Vec<String>) {
    while *index < bytes.len() && bytes[*index] != b'>' {
        match bytes[*index] {
            b'L' => {
                *index += 1;
                parse_signature_class(bytes, index, out, "");
            }
            b'T' => {
                *index += 1;
                while *index < bytes.len() && bytes[*index] != b';' {
                    *index += 1;
                }
                if *index < bytes.len() {
                    *index += 1;
                }
            }
            b'+' | b'-' | b'*' | b'[' => {
                *index += 1;
            }
            _ => {
                *index += 1;
            }
        }
    }
    if *index < bytes.len() && bytes[*index] == b'>' {
        *index += 1;
    }
}

fn write_stack_map_table(pool: &mut ConstantPool, method: &CompiledMethod) -> Vec<u8> {
    let mut out = Vec::new();
    push_u2(&mut out, method.frames.len() as u16);
    let mut previous_locals = method.initial_locals.clone();
    let mut previous_offset: i32 = -1;
    for frame in &method.frames {
        write_frame(
            pool,
            frame,
            &mut previous_locals,
            &mut previous_offset,
            &mut out,
        );
    }
    out
}

fn write_frame(
    pool: &mut ConstantPool,
    frame: &StackMapFrame,
    previous_locals: &mut Vec<VType>,
    previous_offset: &mut i32,
    out: &mut Vec<u8>,
) {
    let delta = i32::from(frame.offset) - *previous_offset - 1;
    let delta = u16::try_from(delta).unwrap_or(0);
    let same_locals = frame.locals == *previous_locals;
    let stack_empty = frame.stack.is_empty();
    if stack_empty && same_locals {
        if delta <= 63 {
            out.push(delta as u8);
        } else {
            out.push(251);
            push_u2(out, delta);
        }
    } else if frame.stack.len() == 1 && same_locals {
        let vti = encode_vti(pool, &frame.stack[0]);
        if delta <= 63 {
            out.push(64 + delta as u8);
            out.extend_from_slice(&vti);
        } else {
            out.push(247);
            push_u2(out, delta);
            out.extend_from_slice(&vti);
        }
    } else if stack_empty
        && frame.locals.len() < previous_locals.len()
        && previous_locals.len() - frame.locals.len() <= 3
        && previous_locals[..frame.locals.len()] == frame.locals[..]
    {
        let chopped = previous_locals.len() - frame.locals.len();
        out.push((251 - chopped) as u8);
        push_u2(out, delta);
    } else if stack_empty
        && frame.locals.len() > previous_locals.len()
        && frame.locals.len() - previous_locals.len() <= 3
        && frame.locals[..previous_locals.len()] == previous_locals[..]
    {
        let appended = frame.locals.len() - previous_locals.len();
        out.push((251 + appended) as u8);
        push_u2(out, delta);
        for ty in &frame.locals[previous_locals.len()..] {
            out.extend_from_slice(&encode_vti(pool, ty));
        }
    } else {
        out.push(255);
        push_u2(out, delta);
        push_u2(out, frame.locals.len() as u16);
        for ty in &frame.locals {
            out.extend_from_slice(&encode_vti(pool, ty));
        }
        push_u2(out, frame.stack.len() as u16);
        for ty in &frame.stack {
            out.extend_from_slice(&encode_vti(pool, ty));
        }
    }
    *previous_locals = frame.locals.clone();
    *previous_offset = i32::from(frame.offset);
}

fn encode_vti(pool: &mut ConstantPool, ty: &VType) -> Vec<u8> {
    match ty {
        VType::Top => vec![0],
        VType::Int => vec![1],
        VType::Float => vec![2],
        VType::Double => vec![3],
        VType::Long => vec![4],
        VType::Null => vec![5],
        VType::UninitializedThis => vec![6],
        VType::Uninitialized(offset) => {
            let mut out = vec![8];
            push_u2(&mut out, *offset);
            out
        }
        VType::Object(name) => {
            let index = pool.class(name);
            let mut out = vec![7];
            push_u2(&mut out, index);
            out
        }
    }
}

#[allow(dead_code)]
fn _cp_check(_: &CpEntry) {}

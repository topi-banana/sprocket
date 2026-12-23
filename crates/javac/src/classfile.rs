use alloc::vec;
use alloc::vec::Vec;

use crate::CompileOptions;
use crate::codegen::{BootstrapMethod, CompiledMethod, MethodGen, StackMapFrame, VType};
use crate::model::{ACC_ABSTRACT, ACC_NATIVE, ACC_STATIC, ClassDecl, ConstValue, MethodDecl};
use crate::pool::{ConstantPool, CpEntry, push_u2, push_u4};
use crate::program::Program;

const STRING_CONCAT_DESCRIPTOR: &str = "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/invoke/CallSite;";

pub(crate) fn compile_class(
    program: &Program,
    class: &ClassDecl,
    options: &CompileOptions,
) -> Vec<u8> {
    let mut pool = ConstantPool::new();
    let mut bootstraps: Vec<BootstrapMethod> = Vec::new();
    let mut compiled_methods: Vec<CompiledMethod> = Vec::new();
    for method in &class.methods {
        compiled_methods.push(MethodGen::compile(
            program,
            class,
            method,
            &mut pool,
            &mut bootstraps,
        ));
    }
    if !class.static_init.is_empty() {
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

    // Fields.
    let mut fields_bytes = Vec::new();
    push_u2(&mut fields_bytes, class.fields.len() as u16);
    for field in &class.fields {
        let name_index = pool.utf8(&field.name);
        let descriptor_index = pool.utf8(&field.ty.descriptor());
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
            push_u2(&mut code_body, 0); // exception table length
            push_u2(&mut code_body, code_attribute_count);
            code_body.extend_from_slice(&code_attributes);
            push_u2(&mut attributes, code_attribute_name);
            push_u4(&mut attributes, code_body.len() as u32);
            attributes.extend_from_slice(&code_body);
            attribute_count += 1;
        }
        if options.parameters && !method.param_names.is_empty() {
            let name = pool.utf8("MethodParameters");
            let mut body = Vec::new();
            body.push(method.param_names.len() as u8);
            for param in &method.param_names {
                let param_name = pool.utf8(param);
                push_u2(&mut body, param_name);
                push_u2(&mut body, 0);
            }
            push_u2(&mut attributes, name);
            push_u4(&mut attributes, body.len() as u32);
            attributes.extend_from_slice(&body);
            attribute_count += 1;
        }
        push_u2(&mut methods_bytes, method.flags);
        push_u2(&mut methods_bytes, name_index);
        push_u2(&mut methods_bytes, descriptor_index);
        push_u2(&mut methods_bytes, attribute_count);
        methods_bytes.extend_from_slice(&attributes);
    }

    // Class attributes.
    let mut class_attributes = Vec::new();
    let mut class_attribute_count = 0u16;
    {
        let name = pool.utf8("SourceFile");
        let source_file = pool.utf8(&class.source_file);
        push_u2(&mut class_attributes, name);
        push_u4(&mut class_attributes, 2);
        push_u2(&mut class_attributes, source_file);
        class_attribute_count += 1;
    }
    if !bootstraps.is_empty() {
        let name = pool.utf8("BootstrapMethods");
        let mut body = Vec::new();
        push_u2(&mut body, bootstraps.len() as u16);
        for bootstrap in &bootstraps {
            let recipe_index = pool.string(&bootstrap.recipe);
            let method_ref = pool.method_handle(
                6,
                "java/lang/invoke/StringConcatFactory",
                "makeConcatWithConstants",
                STRING_CONCAT_DESCRIPTOR,
            );
            push_u2(&mut body, method_ref);
            push_u2(&mut body, 1);
            push_u2(&mut body, recipe_index);
        }
        push_u2(&mut class_attributes, name);
        push_u4(&mut class_attributes, body.len() as u32);
        class_attributes.extend_from_slice(&body);
        class_attribute_count += 1;

        let inner_name = pool.utf8("InnerClasses");
        let lookup_class = pool.class("java/lang/invoke/MethodHandles$Lookup");
        let method_handles_class = pool.class("java/lang/invoke/MethodHandles");
        let lookup_name = pool.utf8("Lookup");
        let mut body = Vec::new();
        push_u2(&mut body, 1);
        push_u2(&mut body, lookup_class);
        push_u2(&mut body, method_handles_class);
        push_u2(&mut body, lookup_name);
        push_u2(&mut body, 0x0019);
        push_u2(&mut class_attributes, inner_name);
        push_u4(&mut class_attributes, body.len() as u32);
        class_attributes.extend_from_slice(&body);
        class_attribute_count += 1;
    }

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

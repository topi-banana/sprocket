use super::*;

pub(crate) fn compile_switch_maps_method(
    class: &ClassDecl,
    pool: &mut ConstantPool,
) -> CompiledMethod {
    let mut code: Vec<u8> = Vec::new();
    let mut line_table: Vec<(u16, u16)> = Vec::new();
    let mut last_line: Option<u32> = None;
    let mut exception_table: Vec<(u16, u16, u16, u16)> = Vec::new();
    let mut frames: Vec<StackMapFrame> = Vec::new();
    let mut has_constants = false;
    for map in class.enum_switch_maps.iter().rev() {
        if last_line != Some(map.line) {
            line_table.push((code.len() as u16, map.line.min(u32::from(u16::MAX)) as u16));
            last_line = Some(map.line);
        }
        let values_desc = format!("()[L{};", map.enum_name);
        let values_index = pool.methodref(&map.enum_name, "values", &values_desc);
        code.push(0xb8);
        code.extend_from_slice(&values_index.to_be_bytes());
        code.push(0xbe); // arraylength
        code.push(0xbc);
        code.push(0x0a); // newarray int
        let field_index = pool.fieldref(&class.internal_name, &map.field_name, "[I");
        code.push(0xb3);
        code.extend_from_slice(&field_index.to_be_bytes());
        for (constant, mapped) in &map.constants {
            has_constants = true;
            let try_start = code.len() as u16;
            code.push(0xb2);
            code.extend_from_slice(&field_index.to_be_bytes());
            let constant_desc = format!("L{};", map.enum_name);
            let constant_index = pool.fieldref(&map.enum_name, constant, &constant_desc);
            code.push(0xb2);
            code.extend_from_slice(&constant_index.to_be_bytes());
            let ordinal_index = pool.methodref(&map.enum_name, "ordinal", "()I");
            code.push(0xb6);
            code.extend_from_slice(&ordinal_index.to_be_bytes());
            emit_switch_map_int(pool, &mut code, *mapped);
            code.push(0x4f); // iastore
            let try_end = code.len() as u16;
            let goto_pc = code.len();
            code.push(0xa7);
            code.extend_from_slice(&[0, 0]);
            let handler_pc = code.len() as u16;
            code.push(0x4b); // astore_0
            let skip_pc = code.len();
            let relative = (skip_pc as i32 - goto_pc as i32) as i16;
            let rel_bytes = relative.to_be_bytes();
            code[goto_pc + 1] = rel_bytes[0];
            code[goto_pc + 2] = rel_bytes[1];
            let catch_index = pool.class("java/lang/NoSuchFieldError");
            exception_table.push((try_start, try_end, handler_pc, catch_index));
            frames.push(StackMapFrame {
                offset: handler_pc,
                locals: Vec::new(),
                stack: alloc::vec![VType::Object("java/lang/NoSuchFieldError".into())],
            });
            frames.push(StackMapFrame {
                offset: skip_pc as u16,
                locals: Vec::new(),
                stack: Vec::new(),
            });
        }
    }
    code.push(0xb1); // return
    CompiledMethod {
        name: "<clinit>".into(),
        descriptor: "()V".into(),
        flags: ACC_STATIC,
        max_stack: if has_constants { 3 } else { 1 },
        max_locals: if has_constants { 1 } else { 0 },
        code,
        line_table,
        local_vars: Vec::new(),
        frames,
        param_names: Vec::new(),
        initial_locals: Vec::new(),
        signature: None,
        throws: Vec::new(),
        annotations: Vec::new(),
        invisible_annotations: Vec::new(),
        deprecated: false,
        annotation_default: None,
        param_synthetic: Vec::new(),
        param_synthetic_flags: Vec::new(),
        param_flags: Vec::new(),
        param_annotations: Vec::new(),
        param_invisible_annotations: Vec::new(),
        exception_table,
    }
}

pub(crate) fn emit_switch_map_int(pool: &mut ConstantPool, code: &mut Vec<u8>, value: i32) {
    match value {
        -1 => code.push(0x02),
        0..=5 => code.push(0x03 + value as u8),
        -128..=127 => {
            code.push(0x10);
            code.push(value as i8 as u8);
        }
        -32768..=32767 => {
            code.push(0x11);
            code.extend_from_slice(&(value as i16).to_be_bytes());
        }
        _ => {
            let index = pool.integer(value);
            if index <= u8::MAX as u16 {
                code.push(0x12);
                code.push(index as u8);
            } else {
                code.push(0x13);
                code.extend_from_slice(&index.to_be_bytes());
            }
        }
    }
}

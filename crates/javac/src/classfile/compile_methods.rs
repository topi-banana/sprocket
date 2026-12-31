use super::*;

pub(crate) fn compile_methods(
    program: &Program,
    class: &ClassDecl,
    pool: &mut ConstantPool,
    bootstraps: &mut Vec<BootstrapMethod>,
) -> Vec<CompiledMethod> {
    let mut compiled_methods: Vec<CompiledMethod> = Vec::new();
    let is_enum = class.flags & sprocket_semantic::model::ACC_ENUM != 0;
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
                pool,
                bootstraps,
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
                slots[index] = Some(MethodGen::compile(program, class, method, pool, bootstraps));
            }
        }
        for (index, method) in class.methods.iter().enumerate() {
            if slots[index].is_none() {
                slots[index] = Some(MethodGen::compile(program, class, method, pool, bootstraps));
            }
        }
        for method in slots.into_iter().flatten() {
            compiled_methods.push(method);
        }
    }
    if !class.enum_switch_maps.is_empty() {
        compiled_methods.push(crate::codegen::compile_switch_maps_method(class, pool));
    } else if !class.static_init.is_empty() || is_enum || class.has_assertions {
        let clinit = MethodDecl {
            name: "<clinit>".into(),
            flags: ACC_STATIC,
            return_ty: sprocket_semantic::model::JType::Void,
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
            program, class, &clinit, pool, bootstraps,
        ));
    }
    compiled_methods
}

use super::*;

pub(crate) fn collect_constant_refs(program: &Program, class: &ClassDecl) -> Vec<String> {
    use sprocket_semantic::model::{AnnotationDecl, AnnotationValue};
    let _ = (
        core::marker::PhantomData::<AnnotationDecl>,
        core::marker::PhantomData::<AnnotationValue>,
    );
    let dummy = MethodDecl {
        name: String::new(),
        flags: 0,
        return_ty: JType::Void,
        params: Vec::new(),
        body: None,
        line: 0,
        closing_line: 0,
        is_constructor: false,
        synthetic_default: false,
        descriptor: String::new(),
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
    let mut pool = ConstantPool::new();
    let mut bootstraps = Vec::new();
    let mut scanner = MethodGen {
        program,
        class,
        method: &dummy,
        pool: &mut pool,
        bootstraps: &mut bootstraps,
        code: Vec::new(),
        labels: Vec::new(),
        fixups: Vec::new(),
        switch_fixups: Vec::new(),
        lines: Vec::new(),
        pending_line: None,
        last_line: None,
        suppress_next_line: false,
        locals: Vec::new(),
        scopes: Vec::new(),
        stack: Vec::new(),
        defined: Vec::new(),
        stack_height: 0,
        max_stack: 0,
        max_locals: 0,
        reachable: true,
        loops: Vec::new(),
        local_visibility_floor: 0,
        slot_floor: 0,
        pending_handlers: Vec::new(),
        terminators: Vec::new(),
        chain_fixed: false,
        finalizers: Vec::new(),
        this_initialized: true,
        this_init_pc: None,
        type_bounds: BTreeMap::new(),
        expected_gtype: None,
        raw_field_access: false,
        in_instance_init: false,
        call_generic_cache: RefCell::new(BTreeMap::new()),
        resolve_call_cache: RefCell::new(BTreeMap::new()),
    };
    let mut out = Vec::new();
    let mut tasks: Vec<(u32, usize, usize)> = Vec::new();
    for (index, method) in class.methods.iter().enumerate() {
        if method.body.is_some() {
            tasks.push((method.line, 0, index));
        }
    }
    for (index, item) in class.instance_init.iter().enumerate() {
        tasks.push((init_item_line(item), 1, index));
    }
    for (index, item) in class.static_init.iter().enumerate() {
        tasks.push((init_item_line(item), 2, index));
    }
    for (index, constant) in class.enum_constants.iter().enumerate() {
        tasks.push((constant.line, 3, index));
    }
    tasks.sort_by_key(|(line, order, index)| (*line, *order, *index));
    for (_, order, index) in tasks {
        match order {
            0 => {
                let method = &class.methods[index];
                if let Some(body) = &method.body {
                    scanner.push_scope();
                    for param in &method.params {
                        scanner.declare_local(&param.name, param.ty.clone(), 0, 0);
                    }
                    scanner.scan_block_refs(body, &mut out);
                    scanner.pop_scope();
                }
            }
            1 => {
                if let sprocket_semantic::model::InitItem::Field { expr, .. } =
                    &class.instance_init[index]
                {
                    scanner.scan_expr_refs(expr, &mut out);
                } else if let sprocket_semantic::model::InitItem::Block(block) =
                    &class.instance_init[index]
                {
                    scanner.scan_block_refs(block, &mut out);
                }
            }
            2 => {
                if let sprocket_semantic::model::InitItem::Field { expr, .. } =
                    &class.static_init[index]
                {
                    scanner.scan_expr_refs(expr, &mut out);
                } else if let sprocket_semantic::model::InitItem::Block(block) =
                    &class.static_init[index]
                {
                    scanner.scan_block_refs(block, &mut out);
                }
            }
            3 => {
                for arg in &class.enum_constants[index].args {
                    scanner.scan_expr_refs(arg, &mut out);
                }
            }
            _ => {}
        }
    }
    let mut constant_field_refs = Vec::new();
    for field in &class.fields {
        if field.flags & ACC_STATIC != 0
            && field.constant.is_some()
            && let Some(init) = &field.constant_init
        {
            scanner.scan_const_field_refs(init, &mut constant_field_refs);
        }
    }
    out.extend(constant_field_refs.into_iter().rev());
    out
}

pub(crate) fn init_item_line(item: &sprocket_semantic::model::InitItem) -> u32 {
    match item {
        sprocket_semantic::model::InitItem::Field { line, .. } => *line,
        sprocket_semantic::model::InitItem::Block(block) => block_first_line(block),
    }
}

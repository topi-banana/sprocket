use super::*;

pub(crate) fn write_stack_map_table(pool: &mut ConstantPool, method: &CompiledMethod) -> Vec<u8> {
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

pub(crate) fn write_frame(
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

pub(crate) fn encode_vti(pool: &mut ConstantPool, ty: &VType) -> Vec<u8> {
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

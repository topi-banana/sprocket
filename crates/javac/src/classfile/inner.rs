use super::*;

#[derive(Debug, Clone)]
struct InnerEntry {
    internal: String,
    outer: Option<String>,
    inner_name: Option<String>,
    flags: u16,
}

pub(crate) struct InnerBuilder {
    entries: Vec<InnerEntry>,
    seen: Vec<String>,
}

impl InnerBuilder {
    pub(crate) fn new() -> Self {
        Self {
            entries: Vec::new(),
            seen: Vec::new(),
        }
    }

    pub(crate) fn add_name(&mut self, program: &Program, name: &str) {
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

    pub(crate) fn add_signature(&mut self, program: &Program, signature: &str) {
        let mut names = Vec::new();
        signature_class_names(signature, &mut names);
        for name in names {
            self.add_name(program, &name);
        }
    }

    pub(crate) fn add_descriptor(&mut self, program: &Program, descriptor: &str) {
        let mut names = Vec::new();
        signature_class_names(descriptor, &mut names);
        for name in names {
            self.add_name(program, &name);
        }
    }

    pub(crate) fn add_cp_since(
        &mut self,
        program: &Program,
        pool: &ConstantPool,
        scan: &mut usize,
    ) {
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

    pub(crate) fn write_entries(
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

impl InnerBuilder {
    pub(crate) fn add_class_children(&mut self, program: &Program, class: &ClassDecl) {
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
            self.add_name(program, &name);
        }
    }
}

pub(crate) fn signature_class_names(signature: &str, out: &mut Vec<String>) {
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

pub(crate) fn parse_signature_class(
    bytes: &[u8],
    index: &mut usize,
    out: &mut Vec<String>,
    prefix: &str,
) {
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

pub(crate) fn parse_signature_type_args(bytes: &[u8], index: &mut usize, out: &mut Vec<String>) {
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

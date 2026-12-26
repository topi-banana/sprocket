use alloc::vec::Vec;

use super::encoding::encode_modified_utf8;
use super::encoding::push_u2;
use super::{ConstantPool, CpEntry};

impl ConstantPool {
    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        push_u2(out, self.entries.len() as u16 + 1);
        for entry in &self.entries {
            let Some(entry) = entry else {
                continue;
            };
            match entry {
                CpEntry::Utf8(value) => {
                    let bytes = encode_modified_utf8(value);
                    out.push(1);
                    push_u2(out, bytes.len() as u16);
                    out.extend_from_slice(&bytes);
                }
                CpEntry::Integer(value) => {
                    out.push(3);
                    out.extend_from_slice(&value.to_be_bytes());
                }
                CpEntry::Float(bits) => {
                    out.push(4);
                    out.extend_from_slice(&bits.to_be_bytes());
                }
                CpEntry::Long(value) => {
                    out.push(5);
                    out.extend_from_slice(&value.to_be_bytes());
                }
                CpEntry::Double(bits) => {
                    out.push(6);
                    out.extend_from_slice(&bits.to_be_bytes());
                }
                CpEntry::Class(index) => {
                    out.push(7);
                    push_u2(out, *index);
                }
                CpEntry::String(index) => {
                    out.push(8);
                    push_u2(out, *index);
                }
                CpEntry::Fieldref(class, nat) => {
                    out.push(9);
                    push_u2(out, *class);
                    push_u2(out, *nat);
                }
                CpEntry::Methodref(class, nat) => {
                    out.push(10);
                    push_u2(out, *class);
                    push_u2(out, *nat);
                }
                CpEntry::InterfaceMethodref(class, nat) => {
                    out.push(11);
                    push_u2(out, *class);
                    push_u2(out, *nat);
                }
                CpEntry::NameAndType(name, descriptor) => {
                    out.push(12);
                    push_u2(out, *name);
                    push_u2(out, *descriptor);
                }
                CpEntry::MethodHandle(kind, reference) => {
                    out.push(15);
                    out.push(*kind);
                    push_u2(out, *reference);
                }
                CpEntry::InvokeDynamic(bootstrap, nat) => {
                    out.push(18);
                    push_u2(out, *bootstrap);
                    push_u2(out, *nat);
                }
            }
        }
    }
}

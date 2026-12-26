//! Constant pool encoding, deduplication, and inspection.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Debug, Clone)]
pub(crate) enum CpEntry {
    Utf8(String),
    Integer(i32),
    Float(u32),
    Long(i64),
    Double(u64),
    Class(u16),
    String(u16),
    Fieldref(u16, u16),
    Methodref(u16, u16),
    #[allow(dead_code)]
    InterfaceMethodref(u16, u16),
    NameAndType(u16, u16),
    MethodHandle(u8, u16),
    InvokeDynamic(u16, u16),
}

#[derive(Debug, Default)]
pub(crate) struct ConstantPool {
    entries: Vec<Option<CpEntry>>,
    utf8_map: BTreeMap<String, u16>,
    class_map: BTreeMap<String, u16>,
    string_map: BTreeMap<String, u16>,
    int_map: BTreeMap<i32, u16>,
    float_map: BTreeMap<u32, u16>,
    long_map: BTreeMap<i64, u16>,
    double_map: BTreeMap<u64, u16>,
    name_and_type_map: BTreeMap<(String, String), u16>,
    fieldref_map: BTreeMap<(String, String, String), u16>,
    methodref_map: BTreeMap<(String, String, String), u16>,
    #[allow(dead_code)]
    interface_methodref_map: BTreeMap<(String, String, String), u16>,
    method_handle_map: BTreeMap<(u8, String, String, String), u16>,
    invoke_dynamic_map: BTreeMap<(u16, String, String), u16>,
}
mod encoding;
mod inspect;
mod members;
mod simple;
mod write;

pub(crate) use encoding::{push_u2, push_u4};

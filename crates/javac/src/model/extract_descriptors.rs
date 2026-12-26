use super::*;

pub(crate) fn jtype_from_descriptor(descriptor: &str) -> JType {
    let mut index = 0usize;
    parse_descriptor_type(descriptor.as_bytes(), &mut index)
}
pub(crate) fn jtypes_from_descriptor(descriptor: &str) -> Vec<JType> {
    let bytes = descriptor.as_bytes();
    let mut index = 0usize;
    let mut result = Vec::new();
    while index < bytes.len() {
        result.push(parse_descriptor_type(bytes, &mut index));
    }
    result
}
pub(crate) fn parse_descriptor_type(bytes: &[u8], index: &mut usize) -> JType {
    if *index >= bytes.len() {
        return JType::Void;
    }
    match bytes[*index] {
        b'V' => {
            *index += 1;
            JType::Void
        }
        b'Z' => {
            *index += 1;
            JType::Boolean
        }
        b'B' => {
            *index += 1;
            JType::Byte
        }
        b'S' => {
            *index += 1;
            JType::Short
        }
        b'C' => {
            *index += 1;
            JType::Char
        }
        b'I' => {
            *index += 1;
            JType::Int
        }
        b'J' => {
            *index += 1;
            JType::Long
        }
        b'F' => {
            *index += 1;
            JType::Float
        }
        b'D' => {
            *index += 1;
            JType::Double
        }
        b'[' => {
            *index += 1;
            JType::Array(Box::new(parse_descriptor_type(bytes, index)))
        }
        b'L' => {
            *index += 1;
            let start = *index;
            while *index < bytes.len() && bytes[*index] != b';' {
                *index += 1;
            }
            let name = String::from_utf8_lossy(&bytes[start..*index]).into_owned();
            if *index < bytes.len() {
                *index += 1;
            }
            JType::Object(name)
        }
        _ => {
            *index += 1;
            JType::Object("java/lang/Object".into())
        }
    }
}

//! Class-file serialization: constant pool, fields, methods, and attributes.

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::CompileOptions;
use crate::codegen::{BootstrapMethod, CompiledMethod, MethodGen, StackMapFrame, VType};
use crate::pool::{ConstantPool, CpEntry, push_u2, push_u4};
use crate::program::Program;
use sprocket_semantic::model::{
    ACC_ABSTRACT, ACC_NATIVE, ACC_STATIC, AnnotationDecl, AnnotationValue, ClassDecl, ConstValue,
    MethodDecl,
};

const STRING_CONCAT_DESCRIPTOR: &str = "(Ljava/lang/invoke/MethodHandles$Lookup;Ljava/lang/String;Ljava/lang/invoke/MethodType;Ljava/lang/String;[Ljava/lang/Object;)Ljava/lang/invoke/CallSite;";

mod annotations;
mod attributes;
mod compile;
mod compile_methods;
mod fields;
mod frames;
mod inner;
mod methods;

pub(crate) use annotations::{
    add_annotation_inner_names, annotation_attributes, annotation_class_names,
    collect_annotation_value_names, encode_annotation_value, write_parameter_annotations,
};
use attributes::write_class_attributes;
pub(crate) use compile::compile_class;
use compile_methods::compile_methods;
use fields::write_fields;
use frames::write_stack_map_table;
use inner::InnerBuilder;
use methods::write_methods;

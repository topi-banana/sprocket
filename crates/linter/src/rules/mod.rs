mod empty_block;
mod naming;
mod unused_variables;

pub(crate) use empty_block::check_empty_blocks;
pub(crate) use naming::check_naming;
pub(crate) use unused_variables::check_unused_variables;

#![allow(clippy::all, clippy::pedantic)]

pub(crate) struct GenericClass {
    pub owner: &'static str,
    pub sig: &'static str,
}

pub(crate) struct GenericField {
    pub owner: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub sig: &'static str,
}

pub(crate) struct GenericMethod {
    pub owner: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub sig: &'static str,
}

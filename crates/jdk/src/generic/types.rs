#![allow(clippy::all, clippy::pedantic)]

pub struct GenericClass {
    pub owner: &'static str,
    pub sig: &'static str,
}

pub struct GenericField {
    pub owner: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub sig: &'static str,
}

pub struct GenericMethod {
    pub owner: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub sig: &'static str,
}

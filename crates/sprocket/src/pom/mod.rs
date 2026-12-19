mod coordinates;
mod dependency;
mod effective;
mod interpolate;
mod managed;
mod model;
mod raw;
#[cfg(test)]
mod tests;

pub(crate) use effective::build_effective;
pub(crate) use interpolate::interpolate;
pub(crate) use model::{Dependency, EffectivePom, MavenScope, RawPom};

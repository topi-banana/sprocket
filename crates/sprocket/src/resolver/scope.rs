use anyhow::{Result, bail};

use crate::pom::MavenScope;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Scope {
    Compile,
    Runtime,
    Test,
    Provided,
    Processor,
}

impl Scope {
    pub(super) fn from_manifest(raw: Option<&str>, default: Self) -> Result<Self> {
        let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
            return Ok(default);
        };
        let normalized = raw.to_ascii_lowercase().replace(['-', '_'], "");
        match normalized.as_str() {
            "compile" | "implementation" | "api" => Ok(Self::Compile),
            "runtime" | "runtimeonly" => Ok(Self::Runtime),
            "test" | "testimplementation" | "testruntimeonly" | "testcompile"
            | "testcompileonly" => Ok(Self::Test),
            "provided" | "compileonly" => Ok(Self::Provided),
            "annotationprocessor"
            | "processor"
            | "build"
            | "builddependency"
            | "testannotationprocessor" => Ok(Self::Processor),
            _ => bail!(
                "invalid dependency scope `{raw}`: expected compile, runtime, test, provided, or annotationProcessor"
            ),
        }
    }
}

pub(crate) const fn propagate_scope(parent: Scope, dependency_scope: MavenScope) -> Option<Scope> {
    match parent {
        Scope::Compile => match dependency_scope {
            MavenScope::Compile => Some(Scope::Compile),
            MavenScope::Runtime => Some(Scope::Runtime),
            _ => None,
        },
        Scope::Runtime => match dependency_scope {
            MavenScope::Compile | MavenScope::Runtime => Some(Scope::Runtime),
            _ => None,
        },
        Scope::Test => match dependency_scope {
            MavenScope::Compile | MavenScope::Runtime => Some(Scope::Test),
            _ => None,
        },
        Scope::Provided => match dependency_scope {
            MavenScope::Compile => Some(Scope::Provided),
            _ => None,
        },
        Scope::Processor => match dependency_scope {
            MavenScope::Compile | MavenScope::Runtime => Some(Scope::Processor),
            _ => None,
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DependencySection {
    Normal,
    Dev,
    Build,
}

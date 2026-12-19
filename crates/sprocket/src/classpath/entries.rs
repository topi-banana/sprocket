use crate::pom::MavenScope;
use crate::resolver::Scope;

use super::entry::{ClasspathEntry, Classpaths};

pub(super) const fn transitive_maven_scope(scope: Scope) -> Option<MavenScope> {
    match scope {
        Scope::Compile => Some(MavenScope::Compile),
        Scope::Runtime => Some(MavenScope::Runtime),
        Scope::Test | Scope::Provided | Scope::Processor => None,
    }
}

pub(super) fn add_entry(classpaths: &mut Classpaths, scope: Scope, entry: ClasspathEntry) {
    match scope {
        Scope::Compile => {
            push_unique(&mut classpaths.compile, entry.clone());
            push_unique(&mut classpaths.runtime, entry.clone());
            push_unique(&mut classpaths.test, entry);
        }
        Scope::Runtime => {
            push_unique(&mut classpaths.runtime, entry.clone());
            push_unique(&mut classpaths.test, entry);
        }
        Scope::Test => push_unique(&mut classpaths.test, entry),
        Scope::Provided => {
            push_unique(&mut classpaths.compile, entry.clone());
            push_unique(&mut classpaths.test, entry);
        }
        Scope::Processor => push_unique(&mut classpaths.processor, entry),
    }
}

fn push_unique(entries: &mut Vec<ClasspathEntry>, entry: ClasspathEntry) {
    if !entries.iter().any(|existing| {
        existing.group == entry.group
            && existing.artifact == entry.artifact
            && existing.classifier == entry.classifier
            && existing.kind == entry.kind
            && existing.workspace_member == entry.workspace_member
    }) {
        entries.push(entry);
    }
}

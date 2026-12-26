use super::*;

#[derive(Clone, Debug)]
pub(crate) struct FreeVarSym {
    pub(crate) origin: String,
    pub(crate) name: String,
    pub(crate) ty: JType,
}

#[derive(Clone, Debug)]
pub(crate) struct VarBinding {
    pub(crate) origin: String,
    pub(crate) name: String,
    pub(crate) ty: JType,
    pub(crate) is_const: bool,
    pub(crate) inside_root: bool,
    pub(crate) rank: u8,
}

#[derive(Default)]
pub(crate) struct CaptureMemo {
    pub(crate) memo: BTreeMap<String, Vec<FreeVarSym>>,
    pub(crate) visiting: BTreeSet<String>,
}

#[derive(Clone, Default)]
pub(crate) struct ScanEnv {
    pub(crate) scopes: Vec<Vec<VarBinding>>, // outermost first
}

impl ScanEnv {
    pub(crate) fn push_scope(&mut self, scope: Vec<VarBinding>) {
        self.scopes.push(scope);
    }

    pub(crate) fn resolve(&self, name: &str) -> Option<VarBinding> {
        for scope in self.scopes.iter().rev() {
            for binding in scope.iter().rev() {
                if binding.name == name {
                    return Some(binding.clone());
                }
            }
        }
        None
    }
}

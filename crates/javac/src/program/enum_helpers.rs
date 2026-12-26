use super::*;

impl Program {
    pub(crate) fn ensure_enum_map(
        &self,
        class_internal: &str,
        enum_name: &str,
        line: u32,
    ) -> (String, String) {
        let root = self.top_root(class_internal);
        let mut state = self.enum_switches.borrow_mut();
        let helper = state.entry(root.clone()).or_insert_with(|| {
            let mut suffix = 1u32;
            let class_name = loop {
                let candidate = format!("{root}${suffix}");
                if !self.index.contains_key(&candidate)
                    && !self.classes.iter().any(|c| c.internal_name == candidate)
                {
                    break candidate;
                }
                suffix += 1;
            };
            EnumSwitchHelperState {
                class_name,
                maps: Vec::new(),
            }
        });
        if let Some(map) = helper.maps.iter().find(|m| m.enum_name == enum_name) {
            return (helper.class_name.clone(), map.field_name.clone());
        }
        let field_name = format!("$SwitchMap${}", enum_name.replace('/', "$"));
        helper.maps.push(EnumSwitchMapState {
            enum_name: enum_name.to_string(),
            field_name: field_name.clone(),
            constants: Vec::new(),
            line,
        });
        (helper.class_name.clone(), field_name)
    }
    pub(crate) fn enum_switch_for(
        &self,
        class_internal: &str,
        enum_name: &str,
        line: u32,
    ) -> (String, String) {
        self.ensure_enum_map(class_internal, enum_name, line)
    }
    pub(crate) fn enum_switch_case_value(
        &self,
        class_internal: &str,
        enum_name: &str,
        constant: &str,
    ) -> i32 {
        let root = self.top_root(class_internal);
        let (_, _) = self.ensure_enum_map(class_internal, enum_name, 0);
        let mut state = self.enum_switches.borrow_mut();
        let helper = state.get_mut(&root).expect("enum helper");
        let map = helper
            .maps
            .iter_mut()
            .find(|map| map.enum_name == enum_name)
            .expect("enum map");
        if let Some((_, value)) = map.constants.iter().find(|(name, _)| name == constant) {
            return *value;
        }
        let value = map.constants.len() as i32 + 1;
        map.constants.push((constant.to_string(), value));
        value
    }
    pub(crate) fn materialize_enum_helpers(&mut self) -> Vec<(String, String)> {
        let state = self.enum_switches.borrow().clone();
        let mut roots_needing_recompile = Vec::new();
        if state.is_empty() {
            return roots_needing_recompile;
        }
        for (root, helper_state) in state.iter() {
            if helper_state.maps.is_empty() {
                continue;
            }
            let Some(template) = self.class_by_internal(root).cloned() else {
                continue;
            };
            let mut helper = template;
            helper.name = String::new();
            helper.internal_name = helper_state.class_name.clone();
            helper.flags = ACC_SUPER | ACC_SYNTHETIC;
            helper.super_name = "java/lang/Object".into();
            helper.interfaces = Vec::new();
            helper.fields = helper_state
                .maps
                .iter()
                .map(|map| FieldDecl {
                    name: map.field_name.clone(),
                    ty: JType::Array(alloc::boxed::Box::new(JType::Int)),
                    flags: ACC_STATIC | ACC_FINAL | ACC_SYNTHETIC,
                    constant: None,
                    constant_init: None,
                    signature: None,
                    annotations: Vec::new(),
                    invisible_annotations: Vec::new(),
                    deprecated: false,
                })
                .collect();
            helper.methods = Vec::new();
            helper.static_init = Vec::new();
            helper.instance_init = Vec::new();
            let first_line = helper_state.maps.first().map_or(1, |map| map.line);
            helper.line = first_line;
            helper.start_line = first_line;
            helper.signature = None;
            helper.annotations = Vec::new();
            helper.invisible_annotations = Vec::new();
            helper.deprecated = false;
            helper.outer = Some(root.clone());
            helper.outer_field = None;
            helper.needs_outer_field = false;
            helper.inner_name = Some(String::new());
            helper.inner_flags = ACC_STATIC | ACC_SYNTHETIC;
            helper.nest_host = Some(root.clone());
            helper.nest_members = Vec::new();
            helper.enum_constants = Vec::new();
            helper.has_assertions = false;
            helper.assertions_disabled_owner = None;
            helper.assertions_status_class = None;
            helper.is_local = true;
            helper.enclosing_method = Some((root.clone(), String::new(), String::new()));
            helper.enum_switch_maps = helper_state
                .maps
                .iter()
                .map(|map| EnumSwitchMapInfo {
                    enum_name: map.enum_name.clone(),
                    field_name: map.field_name.clone(),
                    constants: map.constants.clone(),
                    line: map.line,
                })
                .collect();
            helper.captured_vars = Vec::new();
            helper.local_constants = BTreeMap::new();
            if let Some(root_class) = self.class_by_internal_mut(root) {
                if !root_class.nest_members.contains(&helper.internal_name) {
                    root_class
                        .nest_members
                        .insert(0, helper.internal_name.clone());
                }
            }
            let position = self.classes.len();
            self.index.insert(helper.internal_name.clone(), position);
            self.classes.push(helper);
            roots_needing_recompile.push((root.clone(), helper_state.class_name.clone()));
        }
        roots_needing_recompile
    }
}

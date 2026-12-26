use super::*;

impl Program {
    pub(crate) fn generate_qualified_super_accessors(&mut self) {
        let mut sites: Vec<SuperAccessSite> = Vec::new();
        for class in &self.classes {
            for method in &class.methods {
                if let Some(body) = &method.body {
                    collect_super_sites_block(body, &class.internal_name, &mut sites);
                }
            }
            for item in &class.instance_init {
                collect_super_sites_init(item, &class.internal_name, &mut sites);
            }
            for item in &class.static_init {
                collect_super_sites_init(item, &class.internal_name, &mut sites);
            }
            for constant in &class.enum_constants {
                for arg in &constant.args {
                    collect_super_sites_expr(arg, &class.internal_name, &mut sites);
                }
            }
        }
        let mut additions: Vec<(String, MethodDecl)> = Vec::new();
        let mut site_map: BTreeMap<u32, Vec<QualifiedSuperAccessor>> = BTreeMap::new();
        let mut next_anum = 0usize;
        let mut reused_nums: BTreeMap<(String, String, String, String, bool), usize> =
            BTreeMap::new();
        let mut generated_methods: BTreeMap<(String, String), bool> = BTreeMap::new();
        for site in sites {
            let Some(source_class) = self.class_by_internal(&site.class).cloned() else {
                continue;
            };
            let Some(target_name) = self.class_name_for(&source_class, &site.target) else {
                continue;
            };
            let Some((target_internal, lookup)) = self.qualified_super_parts(&target_name) else {
                continue;
            };
            let Some(target_class) = self.class_by_internal(&target_internal).cloned() else {
                continue;
            };
            if target_class.flags & ACC_INTERFACE != 0
                && source_class
                    .interfaces
                    .iter()
                    .any(|interface| interface == &target_internal)
            {
                continue;
            }
            let Some(resolved) = resolve_super_site(self, &site, &lookup) else {
                continue;
            };
            let make_one =
                |member_owner: String,
                 member_name: String,
                 member_desc: String,
                 member_ty: JType,
                 member_static: bool,
                 kind: AccessorKind,
                 acode: u8,
                 extra_params: Vec<JType>,
                 next_anum: &mut usize,
                 reused_nums: &mut BTreeMap<(String, String, String, String, bool), usize>,
                 additions: &mut Vec<(String, MethodDecl)>,
                 generated_methods: &mut BTreeMap<(String, String), bool>|
                 -> QualifiedSuperAccessor {
                    make_accessor(
                        &target_internal,
                        &target_class,
                        member_owner,
                        member_name,
                        member_desc,
                        member_ty,
                        member_static,
                        kind,
                        acode,
                        extra_params,
                        next_anum,
                        reused_nums,
                        additions,
                        generated_methods,
                    )
                };
            let mut site_accessors = Vec::new();
            match resolved {
                SiteResolved::One {
                    member_owner,
                    member_name,
                    member_desc,
                    member_ty,
                    member_static,
                    kind,
                    acode,
                    extra_params,
                } => {
                    let accessor = make_one(
                        member_owner,
                        member_name,
                        member_desc,
                        member_ty,
                        member_static,
                        kind,
                        acode,
                        extra_params,
                        &mut next_anum,
                        &mut reused_nums,
                        &mut additions,
                        &mut generated_methods,
                    );
                    site_accessors.push(accessor);
                }
                SiteResolved::BoxedPostop {
                    member_owner,
                    member_name,
                    member_desc,
                    member_ty,
                    member_static,
                    op,
                } => {
                    let get1 = make_one(
                        member_owner.clone(),
                        member_name.clone(),
                        member_desc.clone(),
                        member_ty.clone(),
                        member_static,
                        AccessorKind::FieldGet,
                        1,
                        Vec::new(),
                        &mut next_anum,
                        &mut reused_nums,
                        &mut additions,
                        &mut generated_methods,
                    );
                    let set = make_one(
                        member_owner.clone(),
                        member_name.clone(),
                        member_desc.clone(),
                        member_ty.clone(),
                        member_static,
                        AccessorKind::FieldAssign,
                        3,
                        alloc::vec![member_ty.clone()],
                        &mut next_anum,
                        &mut reused_nums,
                        &mut additions,
                        &mut generated_methods,
                    );
                    let get2 = make_one(
                        member_owner,
                        member_name,
                        member_desc,
                        member_ty,
                        member_static,
                        AccessorKind::FieldGet,
                        1,
                        Vec::new(),
                        &mut next_anum,
                        &mut reused_nums,
                        &mut additions,
                        &mut generated_methods,
                    );
                    let _ = op;
                    site_accessors.push(get1);
                    site_accessors.push(set);
                    site_accessors.push(get2);
                }
            }
            site_map.insert(site.site_id, site_accessors);
        }
        for (class_name, method) in additions {
            if let Some(&position) = self.index.get(&class_name) {
                self.classes[position].methods.push(method);
            }
        }
        self.qualified_super_accessors = site_map;
    }
}

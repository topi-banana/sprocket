use super::*;

pub(crate) fn block_has_constructor_call(statements: &[Stmt], is_constructor: bool) -> bool {
    if !is_constructor {
        return false;
    }
    statements.iter().any(|statement| {
        matches!(
            statement,
            Stmt::Expr {
                expr: Expr::Call { callee, .. },
                ..
            } if matches!(
                callee.as_ref(),
                Expr::Super(_) | Expr::This(_) | Expr::SuperQualifier(..)
            )
        )
    })
}

pub(crate) fn block_has_this_constructor_call(statements: &[Stmt]) -> bool {
    statements.iter().any(|statement| {
        matches!(
            statement,
            Stmt::Expr {
                expr: Expr::Call { callee, .. },
                ..
            } if matches!(callee.as_ref(), Expr::This(_))
        )
    })
}

pub(crate) fn compute_class_freevars(
    index: usize,
    classes: &[ClassDecl],
    memo: &mut CaptureMemo,
) -> Vec<FreeVarSym> {
    let class = &classes[index];
    if let Some(cached) = memo.memo.get(&class.internal_name) {
        return cached.clone();
    }
    if !memo.visiting.insert(class.internal_name.clone()) {
        return Vec::new();
    }
    let outer_scopes = build_outer_scopes(class, classes);
    let mut env = ScanEnv::default();
    for scope in outer_scopes {
        env.push_scope(scope);
    }
    let mut scanner = FreeVarScanner {
        classes,
        memo,
        vars: Vec::new(),
        seen: BTreeSet::new(),
    };
    scanner.scan_class_body(index, &env);
    let vars = scanner.vars;
    memo.visiting.remove(&class.internal_name);
    memo.memo.insert(class.internal_name.clone(), vars.clone());
    vars
}

pub(crate) fn compute_class_captures(index: usize, classes: &[ClassDecl]) -> Vec<CaptureVar> {
    let class = &classes[index];
    let mut memo = CaptureMemo::default();
    let fvs = compute_class_freevars(index, classes, &mut memo);
    if fvs.is_empty() {
        return Vec::new();
    }
    let outer_scopes = build_outer_scopes(class, classes);
    let mut origin_rank: BTreeMap<String, u8> = BTreeMap::new();
    for scope in outer_scopes {
        for binding in scope {
            origin_rank.entry(binding.origin).or_insert(binding.rank);
        }
    }
    let mut field_by_origin: BTreeMap<String, String> = BTreeMap::new();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for sym in fvs.iter().rev() {
        let count = counts.entry(sym.name.clone()).or_insert(0);
        let field = if *count == 0 {
            alloc::format!("val${}", sym.name)
        } else {
            alloc::format!("val${}${}", sym.name, *count)
        };
        *count += 1;
        field_by_origin.insert(sym.origin.clone(), field);
    }
    let mut result = Vec::new();
    for sym in fvs {
        let Some(field) = field_by_origin.get(&sym.origin).cloned() else {
            continue;
        };
        let distance = origin_rank.get(&sym.origin).copied().unwrap_or(255);
        result.push(CaptureVar {
            source: sym.name,
            field,
            ty: sym.ty,
            origin: sym.origin,
            distance,
        });
    }
    result
}

pub(crate) fn simple_local_type(expr: &Expr) -> JType {
    match expr {
        Expr::IntLit(..) => JType::Int,
        Expr::LongLit(..) => JType::Long,
        Expr::FloatLit(..) => JType::Float,
        Expr::DoubleLit(..) => JType::Double,
        Expr::CharLit(..) => JType::Char,
        Expr::BoolLit(..) => JType::Boolean,
        Expr::StringLit(..) => JType::Object("java/lang/String".into()),
        Expr::New { type_name, .. } => JType::Object(type_name.clone()),
        Expr::NullLit(..) => JType::Object("java/lang/Object".into()),
        _ => JType::Object("java/lang/Object".into()),
    }
}

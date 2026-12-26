use super::*;

pub(crate) fn pick_overload_from(
    all: &[&MethodDecl],
    owner: &str,
    _method_name: &str,
    args: &[JType],
    _constructor: bool,
    classes: &[ClassDecl],
) -> Option<MethodInfo> {
    if all.is_empty() {
        return None;
    }
    let candidates: Vec<&MethodDecl> = all
        .iter()
        .copied()
        .filter(|method| method.params.len() == args.len())
        .collect();
    let program_like_assign = |from: &JType, to: &JType| assignable_with_boxing(from, to, classes);
    let exact = best_return_candidate(
        candidates
            .iter()
            .copied()
            .filter(|method| {
                method
                    .params
                    .iter()
                    .zip(args)
                    .all(|(param, arg)| &param.ty == arg)
            })
            .collect(),
        classes,
    );
    let widening_matches: Vec<&MethodDecl> = candidates
        .iter()
        .copied()
        .filter(|method| {
            method
                .params
                .iter()
                .zip(args)
                .all(|(param, arg)| program_like_assign(arg, &param.ty))
        })
        .collect();
    let widening = if widening_matches.is_empty() {
        None
    } else {
        let specific: Vec<&MethodDecl> = widening_matches
            .iter()
            .copied()
            .filter(|candidate| {
                widening_matches.iter().all(|other| {
                    core::ptr::eq(*candidate, *other)
                        || candidate
                            .params
                            .iter()
                            .zip(&other.params)
                            .all(|(left, right)| {
                                assignable_with_boxing(&left.ty, &right.ty, classes)
                            })
                })
            })
            .collect();
        if specific.is_empty() {
            best_return_candidate(widening_matches, classes)
        } else {
            best_return_candidate(specific, classes)
        }
    };
    let mut varargs_candidates: Vec<&MethodDecl> = Vec::new();
    if exact.is_none() && widening.is_none() {
        for method in all.iter().copied() {
            if method.flags & 0x0080 == 0 || method.params.is_empty() {
                continue;
            }
            let fixed = method.params.len() - 1;
            if args.len() < fixed {
                continue;
            }
            let Some(JType::Array(element)) = method.params.last().map(|param| &param.ty) else {
                continue;
            };
            if !method.params[..fixed]
                .iter()
                .zip(&args[..fixed])
                .all(|(param, arg)| program_like_assign(arg, &param.ty))
            {
                continue;
            }
            let compatible = if args.len() == method.params.len()
                && program_like_assign(&args[fixed], &method.params[fixed].ty)
            {
                true
            } else {
                args[fixed..]
                    .iter()
                    .all(|arg| program_like_assign(arg, element))
            };
            if compatible {
                varargs_candidates.push(method);
            }
        }
    }
    let varargs = if varargs_candidates.is_empty() {
        None
    } else {
        let mut best = varargs_candidates[0];
        for (index, candidate) in varargs_candidates.iter().enumerate().skip(1) {
            let _ = index;
            if varargs_more_specific(candidate, best, args.len(), classes) {
                best = candidate;
            }
        }
        Some(best)
    };
    let selected = exact
        .or(widening)
        .or(varargs)
        .or_else(|| candidates.first().copied())?;
    Some(MethodInfo {
        owner: owner.to_string(),
        name: selected.name.clone(),
        descriptor: selected.descriptor.clone(),
        flags: selected.flags,
        return_ty: selected.return_ty.clone(),
        params: selected
            .params
            .iter()
            .map(|param| param.ty.clone())
            .collect(),
        varargs_generic: selected.flags & crate::model::ACC_VARARGS != 0
            && selected.params.last().is_some_and(|param| {
                matches!(&param.ty, JType::Array(element) if matches!(element.as_ref(), JType::Object(_)))
            })
            && selected.signature.as_ref().is_some_and(|signature| {
                signature.starts_with('<')
                    || signature.contains("TT;")
                    || signature.contains("TE;")
                    || signature.contains("TV;")
            }),
        is_constructor: selected.is_constructor,
    })
}

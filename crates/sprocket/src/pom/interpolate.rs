use std::collections::BTreeMap;

pub(crate) fn interpolate(input: &str, properties: &BTreeMap<String, String>) -> String {
    let mut current = input.to_owned();
    for _ in 0..20 {
        if !current.contains("${") {
            break;
        }
        let mut result = String::with_capacity(current.len());
        let mut rest = current.as_str();
        let mut changed = false;
        while let Some(start) = rest.find("${") {
            result.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            if let Some(end) = after.find('}') {
                let key = &after[..end];
                if let Some(value) = properties.get(key) {
                    result.push_str(value);
                    changed = true;
                } else {
                    result.push_str("${");
                    result.push_str(key);
                    result.push('}');
                }
                rest = &after[end + 1..];
            } else {
                result.push_str(&rest[start..]);
                rest = "";
            }
        }
        result.push_str(rest);
        if !changed || result == current {
            return result;
        }
        current = result;
    }
    current
}

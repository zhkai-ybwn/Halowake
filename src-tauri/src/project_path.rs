//! Resolve aliases while the directory exists. The filesystem supplies the case,
//! so two distinct entries on a case-sensitive volume stay distinct.
pub(crate) fn identity(path: &str) -> String {
    let resolved = std::fs::canonicalize(path).ok();
    let raw = resolved.as_ref().and_then(|p| p.to_str()).unwrap_or(path);
    let win = raw.as_bytes().get(1) == Some(&b':') || raw.starts_with(r"\\") || raw.starts_with("//");
    let mut key = if win {
        if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
            format!("//{}", unc.replace('\\', "/"))
        } else {
            raw.strip_prefix(r"\\?\").unwrap_or(raw).replace('\\', "/")
        }
    } else {
        raw.to_owned()
    };
    if win && key.as_bytes().get(1) == Some(&b':') {
        key[0..1].make_ascii_uppercase();
    }
    let min = if win && key.as_bytes().get(1) == Some(&b':') { 3 } else { 1 };
    while key.len() > min && key.ends_with('/') { key.pop(); }
    key
}

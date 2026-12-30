//! Bound support output without changing the values used to execute commands.
const MAX_CHARS: usize = 2048;

fn restricted_word(word: &str) -> bool {
    let key = word.to_ascii_lowercase();
    // Preserve the fixed switches used by the Windows command launcher.
    if matches!(key.as_str(), "/d" | "/s" | "/c") {
        return false;
    }
    let compact = key.replace(['-', '_'], "");
    [
        "authorization", "bearer", "cookie", "token", "password", "passwd", "apikey",
        "secret", "credential", "privatekey", "accesskey", "sessionid", "auth=", "auth:",
        "xauth", "clientkey", "sig=", "signature=", "ghp", "githubpat", "sklive",
    ]
    .iter()
    .any(|marker| compact.contains(marker))
        || ["sk-", "gho_", "ghs_", "glpat-", "xoxb-", "xoxp-", "://", ":\\", ":/", "\\\\", "\\u005c"]
            .iter().any(|prefix| key.contains(prefix))
        || key.split(['=', '\'', '"', '(', '[', ':', '：', ','])
            .any(|part| part.starts_with('/') || part.starts_with("~/") || part.starts_with("~\\"))
        || matches!(key.as_str(), "--key" | "--auth" | "--pass" | "basic" | "-p")
        || key.starts_with("--key=") || key.starts_with("--pass=")
}

pub(crate) fn diagnostic(input: &str) -> String {
    // Scan the bounded prefix before returning any part of a suspect word. Quoted
    // arguments and authorization headers can span several whitespace-separated words.
    let mut plain = String::new();
    let mut chars = input.chars().take(MAX_CHARS + 1).peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for code in chars.by_ref() {
                if ('@'..='~').contains(&code) {
                    break;
                }
            }
        } else if ch.is_whitespace() {
            plain.push(' ');
        } else if !ch.is_control() {
            plain.push(ch);
        }
    }
    let mut offset = 0;
    for word in plain.split_inclusive(' ') {
        if restricted_word(word.trim_end()) {
            plain = format!("{}[redacted]", &plain[..offset]);
            break;
        }
        offset += word.len();
    }
    if plain.chars().count() > MAX_CHARS {
        plain = plain.chars().take(MAX_CHARS - 1).chain(['…']).collect();
    }
    plain
}

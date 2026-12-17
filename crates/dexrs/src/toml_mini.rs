//! Minimal, zero-dependency TOML lexical helpers shared by `defaults` (`~/.config/dexrs/default.toml`)
//! and `commands::vm_config` (`--config <scenario.toml>`).

/// Strips a `#` comment outside single- or double-quoted strings.
#[must_use]
pub(crate) fn strip_toml_comment(line: &str) -> &str {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_double => escaped = true,
            '"' if !in_single => in_double = !in_double,
            '\'' if !in_double => in_single = !in_single,
            '#' if !in_double && !in_single => return line.get(..idx).unwrap_or(line),
            _ => {}
        }
    }
    line
}

/// Splits a `key = value` line at the first `=` outside quotes.
#[must_use]
pub(crate) fn split_toml_kv(line: &str) -> Option<(&str, &str)> {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_double => escaped = true,
            '"' if !in_single => in_double = !in_double,
            '\'' if !in_double => in_single = !in_single,
            '=' if !in_double && !in_single => {
                return Some((line.get(..idx)?.trim(), line.get(idx + 1..)?.trim()));
            }
            _ => {}
        }
    }
    None
}

/// Unquotes a single-quoted literal string, a double-quoted basic string (unescaping `\n`, `\r`,
/// `\t`, `\\`, `\"`), or trims a bare token.
#[must_use]
pub(crate) fn unquote_toml_str(s: &str) -> String {
    let t = s.trim();
    if let Some(inner) = t.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')) {
        return inner.to_owned();
    }
    if let Some(inner) = t.strip_prefix('"').and_then(|x| x.strip_suffix('"')) {
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('\\') | None => out.push('\\'),
                    Some('"') => out.push('"'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                }
            } else {
                out.push(c);
            }
        }
        return out;
    }
    t.to_owned()
}

/// Returns net nesting depth of `[...]` / `{...}` outside quoted strings.
#[must_use]
pub(crate) fn toml_bracket_balance(s: &str) -> i32 {
    let mut depth = 0i32;
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for ch in s.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_double => escaped = true,
            '"' if !in_single => in_double = !in_double,
            '\'' if !in_double => in_single = !in_single,
            '[' | '{' if !in_double && !in_single => depth += 1,
            ']' | '}' if !in_double && !in_single => depth -= 1,
            _ => {}
        }
    }
    depth
}

/// Splits a dotted TOML table header (e.g. `eval.mock` or `"vm classes"`) into unquoted segments.
#[must_use]
pub(crate) fn split_toml_header_parts(header: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for ch in header.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_double => {
                cur.push(ch);
                escaped = true;
            }
            '"' if !in_single => {
                in_double = !in_double;
                cur.push(ch);
            }
            '\'' if !in_double => {
                in_single = !in_single;
                cur.push(ch);
            }
            '.' if !in_double && !in_single => {
                let p = unquote_toml_str(&cur);
                if !p.is_empty() {
                    parts.push(p);
                }
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    let p = unquote_toml_str(&cur);
    if !p.is_empty() {
        parts.push(p);
    }
    parts
}

/// Splits `s` by `delim` at bracket depth 0 outside quoted strings.
#[must_use]
pub(crate) fn split_toml_top_level(s: &str, delim: char) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    let mut depth = 0i32;
    for ch in s.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_double => {
                cur.push(ch);
                escaped = true;
            }
            '"' if !in_single => {
                in_double = !in_double;
                cur.push(ch);
            }
            '\'' if !in_double => {
                in_single = !in_single;
                cur.push(ch);
            }
            '[' | '{' if !in_double && !in_single => {
                depth += 1;
                cur.push(ch);
            }
            ']' | '}' if !in_double && !in_single => {
                depth -= 1;
                cur.push(ch);
            }
            c if c == delim && !in_double && !in_single && depth == 0 => {
                parts.push(std::mem::take(&mut cur));
            }
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() {
        parts.push(cur);
    }
    parts
}

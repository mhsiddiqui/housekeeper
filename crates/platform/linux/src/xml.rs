//! Scanning simple, stable XML (AppStream metainfo, zypper's `--xmlout`) for the elements and attributes Housekeeper
//! reads, instead of parsing it as general XML.

/// `(attributes, body)` of every `<name …>body</name>` element, in order. Self-closing elements have no body and are
/// skipped.
pub(crate) fn tagged<'t>(text: &'t str, name: &'t str) -> impl Iterator<Item = (&'t str, &'t str)> + 't {
    let open = format!("<{name}");
    let close = format!("</{name}>");
    let mut rest = text;
    std::iter::from_fn(move || {
        loop {
            let start = rest.find(&open)?;
            let after = &rest[start + open.len()..];
            // `<id>` must not match `<identifier>`.
            if !after.starts_with(['>', ' ', '\t', '\n', '\r']) {
                rest = after;
                continue;
            }
            let end_of_tag = after.find('>')?;
            let attributes = &after[..end_of_tag];
            let body_start = &after[end_of_tag + 1..];
            if attributes.ends_with('/') {
                rest = body_start;
                continue;
            }
            let body_end = body_start.find(&close)?;
            rest = &body_start[body_end + close.len()..];
            return Some((attributes, &body_start[..body_end]));
        }
    })
}

/// The attributes of the first `<name …>` or `<name …/>` element in `text`.
pub(crate) fn first_tag<'t>(text: &'t str, name: &str) -> Option<&'t str> {
    let open = format!("<{name}");
    let mut rest = text;
    loop {
        let after = &rest[rest.find(&open)? + open.len()..];
        if after.starts_with(['>', '/', ' ', '\t', '\n', '\r']) {
            let attributes = &after[..after.find('>')?];
            return Some(attributes.strip_suffix('/').unwrap_or(attributes));
        }
        rest = after;
    }
}

/// The value of `name="…"` (or `'…'`) among an element's attributes.
pub(crate) fn attribute<'a>(attributes: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = attributes;
    while let Some(at) = rest.find(name) {
        let before_ok = at == 0 || rest[..at].ends_with(char::is_whitespace);
        let after = rest[at + name.len()..].trim_start();
        if let (true, Some(value)) = (before_ok, after.strip_prefix('=')) {
            let value = value.trim_start();
            let quote = value.chars().next()?;
            if quote == '"' || quote == '\'' {
                let value = &value[1..];
                return value.find(quote).map(|end| &value[..end]);
            }
        }
        rest = &rest[at + name.len()..];
    }
    None
}

pub(crate) fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        match rest[start..].find("-->") {
            Some(end) => rest = &rest[start + end + 3..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

pub(crate) fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

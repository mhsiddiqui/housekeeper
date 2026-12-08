//! The freedesktop key-file format that desktop entries, `mimeapps.list` and `mimeinfo.cache` are written in: groups
//! in `[brackets]` and `key=value` lines. Only what those files need: no localised keys, no escapes.

/// One `[group]` and its `key=value` lines, in order.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Group {
    pub name: String,
    pub entries: Vec<(String, String)>,
}

impl Group {
    /// The value of `key`, as written.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }

    /// The value of `key` read as a `;`-separated list, empty items left out.
    pub fn list(&self, key: &str) -> Vec<&str> {
        self.get(key).map(split_list).unwrap_or_default()
    }

    /// Whether `key` is `true`.
    pub fn flag(&self, key: &str) -> bool {
        self.get(key) == Some("true")
    }
}

/// `a;b;c;` as `a`, `b`, `c`.
pub(crate) fn split_list(value: &str) -> Vec<&str> {
    value
        .split(';')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .collect()
}

/// The groups of `text`, in order. Comments and blank lines are skipped; a line before the first group is ignored.
pub(crate) fn parse(text: &str) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
            groups.push(Group {
                name: name.to_string(),
                entries: Vec::new(),
            });
        } else if let (Some(group), Some((key, value))) = (groups.last_mut(), line.split_once('=')) {
            group
                .entries
                .push((key.trim_end().to_string(), value.trim_start().to_string()));
        }
    }
    groups
}

/// The group called `name`.
pub(crate) fn group<'a>(groups: &'a [Group], name: &str) -> Option<&'a Group> {
    groups.iter().find(|group| group.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_keys_and_lists_are_read_and_the_rest_is_skipped() {
        let groups = parse(
            "stray=1\n# comment\n[Default Applications]\ntext/html = a.desktop;b.desktop;\n\n[Removed Associations]\n\
             text/html=c.desktop\nName[de]=localised\n",
        );
        assert_eq!(groups.len(), 2);
        let defaults = group(&groups, "Default Applications").unwrap();
        assert_eq!(defaults.list("text/html"), ["a.desktop", "b.desktop"]);
        assert_eq!(
            group(&groups, "Removed Associations").unwrap().get("text/html"),
            Some("c.desktop")
        );
        assert_eq!(group(&groups, "Removed Associations").unwrap().get("Name"), None);
        assert!(group(&groups, "Nothing").is_none());
    }
}

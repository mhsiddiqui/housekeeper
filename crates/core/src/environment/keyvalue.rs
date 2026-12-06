//! `NAME=value` files: systemd's `environment.d`, which replaces `$NAME` and `${NAME}` in values, and pam_env's
//! `/etc/environment`, which keeps them as written.

use super::script::{Action, Parsed, Piece, Statement, is_name, word};

/// Reads `text`; `expands` replaces `$NAME` in values.
pub(super) fn parse(text: &str, expands: bool) -> Parsed {
    let mut parsed = Parsed::default();
    for (index, line) in text.lines().enumerate() {
        let line_text = line.trim();
        if line_text.is_empty() || line_text.starts_with(['#', ';']) {
            continue;
        }
        let assignment = line_text.strip_prefix("export ").unwrap_or(line_text).trim_start();
        let Some((name, value)) = assignment.split_once('=') else {
            continue;
        };
        let name = name.trim();
        if !is_name(name) {
            continue;
        }
        let value = value.trim();
        let value = if expands {
            word(value)
        } else {
            vec![Piece::Text(unquote(value).to_string())]
        };
        parsed.push(Statement {
            line: index + 1,
            conditional: false,
            in_function: false,
            guards: Vec::new(),
            action: Action::Set {
                name: name.to_string(),
                value: vec![value],
                export: true,
            },
        });
    }
    parsed
}

/// The value without the quotes around it.
fn unquote(value: &str) -> &str {
    for quote in ['"', '\''] {
        if let Some(inner) = value.strip_prefix(quote).and_then(|rest| rest.strip_suffix(quote)) {
            return inner;
        }
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sets(parsed: &Parsed) -> Vec<(usize, String, Vec<Piece>)> {
        parsed
            .statements
            .iter()
            .filter_map(|s| match &s.action {
                Action::Set { name, value, .. } => Some((s.line, name.clone(), value[0].clone())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn environment_d_expands_and_pam_env_does_not() {
        let text = "# comment\nPATH=$PATH:/snap/bin\n\nXDG_DATA_DIRS=\"${XDG_DATA_DIRS:-/usr/share}\":/var/lib/x\nnot a line\n";
        let expanded = parse(text, true);
        assert_eq!(
            sets(&expanded),
            [
                (
                    2,
                    "PATH".to_string(),
                    vec![Piece::Var("PATH".into()), Piece::Text(":/snap/bin".into())]
                ),
                (
                    4,
                    "XDG_DATA_DIRS".to_string(),
                    vec![
                        Piece::Default {
                            name: "XDG_DATA_DIRS".into(),
                            word: vec![Piece::Text("/usr/share".into())],
                            alt: false
                        },
                        Piece::Text(":/var/lib/x".into())
                    ]
                ),
            ]
        );
        let plain = parse("PATH=\"/usr/local/bin:/usr/bin\"\nexport LANG=C\nA=$B\n", false);
        assert_eq!(
            sets(&plain),
            [
                (
                    1,
                    "PATH".to_string(),
                    vec![Piece::Text("/usr/local/bin:/usr/bin".into())]
                ),
                (2, "LANG".to_string(), vec![Piece::Text("C".into())]),
                (3, "A".to_string(), vec![Piece::Text("$B".into())]),
            ]
        );
    }
}

//! `housekeeper leftovers`: the folders apps that are no longer installed left behind (plan 10.2, D68).

use std::io::{self, Write};
use std::path::Path;

use housekeeper_core::{Leftover, Removed, RemovedItem};

use crate::env::tilde;
use crate::show::kind_text;
use crate::table::human_size;
use crate::updates::ago;

/// Each removed app with its folders, and the totals; what to do with them, and what is not covered, goes to `err`.
pub fn render(removed: &Removed, home: &Path, now: i64, out: &mut impl Write, err: &mut impl Write) -> io::Result<()> {
    if removed.items.is_empty() {
        writeln!(out, "No app that is no longer installed has left a folder behind.")?;
    } else {
        let folders: usize = removed.items.iter().map(|item| item.folders.len()).sum();
        let bytes: u64 = removed.items.iter().map(RemovedItem::bytes).sum();
        writeln!(
            out,
            "{} no longer installed {} left {} behind, {} in all.",
            crate::count(removed.items.len(), "app"),
            if removed.items.len() == 1 { "has" } else { "have" },
            crate::count(folders, "folder"),
            human_size(bytes),
        )?;
        for item in &removed.items {
            writeln!(out)?;
            writeln!(
                out,
                "{} ({}), last seen installed {}",
                item.display_name(),
                item.key,
                ago(item.last_seen, now)
            )?;
            for folder in &item.folders {
                writeln!(out, "  {}", folder_text(folder, home))?;
            }
        }
        writeln!(
            err,
            "\n`housekeeper leftovers --remove` moves the caches nothing else uses to the Trash; `--which all` moves \
             your settings and data too. Only apps a scan saw installed are named."
        )?;
    }
    for warning in &removed.warnings {
        writeln!(err, "warning: {warning}")?;
    }
    Ok(())
}

/// `~/.cache/Slack  cache, 1.2 GB; goes to the Trash with --remove`.
fn folder_text(folder: &Leftover, home: &Path) -> String {
    let kind = kind_text(folder.kind);
    let size = match folder.size_bytes {
        Some(bytes) if folder.size_complete => format!("{kind}, {}", human_size(bytes)),
        Some(bytes) => format!("{kind}, at least {}", human_size(bytes)),
        None => kind.to_string(),
    };
    let mut notes = vec![size];
    if folder.preselected() {
        notes.push("goes to the Trash with --remove".to_string());
    } else if folder.kind.is_user_data() {
        notes.push("yours: kept unless you choose --which all".to_string());
    } else {
        notes.push("kept unless you choose --which all".to_string());
    }
    if !folder.also_used_by.is_empty() {
        notes.push(format!("{} may still use it", folder.also_used_by.join(", ")));
    }
    if folder.unseen_copies {
        notes.push("copies Housekeeper does not read may still use it".to_string());
    }
    format!("{}  {}", tilde(&folder.path.to_string_lossy(), home), notes.join("; "))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use housekeeper_core::{LeftoverKind, SourceId};

    use super::*;

    fn folder(path: &str, kind: LeftoverKind, bytes: u64) -> Leftover {
        Leftover {
            path: PathBuf::from(path),
            kind,
            size_bytes: Some(bytes),
            size_complete: true,
            also_used_by: Vec::new(),
            unseen_copies: false,
            identity: None,
        }
    }

    fn removed() -> Removed {
        let mut shared = folder("/home/u/.config/Slack", LeftoverKind::Config, 400_000_000);
        shared.also_used_by = vec!["snap:slack".into()];
        Removed {
            items: vec![RemovedItem {
                key: "dpkg:slack".into(),
                source: SourceId::new("dpkg"),
                name: "slack-desktop".into(),
                title: Some("Slack".into()),
                last_seen: 1_000,
                folders: vec![
                    shared,
                    folder("/home/u/.cache/Slack", LeftoverKind::Cache, 1_200_000_000),
                ],
            }],
            warnings: Vec::new(),
        }
    }

    #[test]
    fn it_names_each_app_when_it_was_last_seen_and_what_happens_to_each_folder() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        render(&removed(), Path::new("/home/u"), 1_000 + 3 * 86_400, &mut out, &mut err).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(out.starts_with("1 app no longer installed has left 2 folders behind, 1.6 GB in all."));
        assert!(out.contains("Slack (dpkg:slack), last seen installed 3 days ago"));
        assert!(out.contains(
            "  ~/.config/Slack  settings, 400.0 MB; yours: kept unless you choose --which all; snap:slack may still use it"
        ));
        assert!(out.contains("  ~/.cache/Slack  cache, 1.2 GB; goes to the Trash with --remove"));
        assert!(
            String::from_utf8(err)
                .unwrap()
                .contains("`housekeeper leftovers --remove`")
        );
    }

    #[test]
    fn it_says_so_when_nothing_was_left() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        render(&Removed::default(), Path::new("/home/u"), 0, &mut out, &mut err).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "No app that is no longer installed has left a folder behind.\n"
        );
        assert!(err.is_empty());
    }
}

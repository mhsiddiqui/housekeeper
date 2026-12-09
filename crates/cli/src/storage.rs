//! `housekeeper storage`: where the disk goes (plan 10.1, D67).

use std::io::{self, Write};
use std::path::Path;

use housekeeper_core::text::utc_timestamp;
use housekeeper_core::{LastSign, SignFrom, Storage, StorageFolder, StorageItem};

use crate::env::tilde;
use crate::show::kind_text;
use crate::table::{Table, human_size};
use crate::updates::ago;

/// How many items [`render`] lists unless it is asked for every one.
pub const DEFAULT_LIMIT: usize = 20;

/// What was asked for.
pub struct View {
    /// How many of the biggest items to list; `None` lists every one.
    pub limit: Option<usize>,
    /// Also list the folders of each item listed.
    pub folders: bool,
    /// The result is the stored one, so `out` says how old it is.
    pub stored: bool,
}

/// The totals, each source's share, then the biggest items; how old a stored result is goes to `err`.
pub fn render(
    storage: &Storage,
    view: &View,
    home: &Path,
    now: i64,
    out: &mut impl Write,
    err: &mut impl Write,
) -> io::Result<()> {
    writeln!(
        out,
        "Installed items take {} in their own files and {} in the folders named after them (settings, caches and \
         data): {} in all.",
        human_size(storage.installed_bytes),
        human_size(storage.folders_bytes),
        human_size(storage.total_bytes()),
    )?;
    let listed = storage.listed_installed_bytes();
    writeln!(
        out,
        "Of the own files, {} are the apps and tools `housekeeper list` shows (the size the desktop app's sidebar and \
         Installed add up) and {} are libraries, runtimes and other components.",
        human_size(listed),
        human_size(storage.installed_bytes - listed),
    )?;

    writeln!(out)?;
    let mut sources = Table::new(["SOURCE", "ITEMS", "INSTALLED", "FOLDERS", "TOTAL"]);
    for source in &storage.sources {
        sources.row([
            source.label.clone(),
            source.items.to_string(),
            source.installed_bytes.map_or("-".to_string(), human_size),
            human_size(source.folders_bytes),
            human_size(source.installed_bytes.unwrap_or(0) + source.folders_bytes),
        ]);
    }
    sources.write(out)?;

    let listed = view
        .limit
        .map_or(storage.items.len(), |limit| limit.min(storage.items.len()));
    if listed > 0 {
        writeln!(out)?;
        if listed < storage.items.len() {
            writeln!(
                out,
                "The {listed} biggest of {} items (`--all` lists every one):",
                storage.items.len()
            )?;
        }
        let mut items = Table::new(["ITEM", "INSTALLED", "FOLDERS", "TOTAL", "LAST SIGN OF USE", "ID"]);
        for item in &storage.items[..listed] {
            items.row([
                item.name.clone(),
                item.installed_bytes.map_or("unknown".to_string(), human_size),
                folders_text(item),
                human_size(item.total_bytes),
                sign_text(item.last_sign),
                format!("{}:{}", item.source, item.id),
            ]);
        }
        items.write(out)?;
        if view.folders {
            writeln!(out)?;
            for item in storage.items[..listed].iter().filter(|item| !item.folders.is_empty()) {
                writeln!(out, "{} ({}:{})", item.name, item.source, item.id)?;
                for folder in &item.folders {
                    writeln!(out, "  {}", folder_text(folder, home))?;
                }
            }
        }
    }

    if storage.unmeasured > 0 {
        writeln!(
            err,
            "{} no source reports a size for and that have no folder of their own are left out.",
            crate::count(storage.unmeasured, "item")
        )?;
    }
    writeln!(
        err,
        "LAST SIGN OF USE is the latest write in an item's own folders or the last time it opened a document (from \
         `recently-used.xbel`); `-` means there is no sign, not that the item is unused."
    )?;
    writeln!(
        err,
        "A folder shared by several items (marked in `--folders`) is in the total of each, and once in the totals above."
    )?;
    if view.stored {
        writeln!(
            err,
            "Measured {}; `housekeeper storage` measures again.",
            ago(storage.measured_at, now)
        )?;
    }
    for warning in &storage.warnings {
        writeln!(err, "warning: {warning}")?;
    }
    Ok(())
}

/// `2026-11-30 (a document)`, or `-` when there is no sign.
pub fn sign_text(sign: Option<LastSign>) -> String {
    match sign {
        Some(sign) => format!(
            "{} ({})",
            &utc_timestamp(sign.at)[..10],
            match sign.from {
                SignFrom::Folders => "its folders",
                SignFrom::Documents => "a document",
            }
        ),
        None => "-".to_string(),
    }
}

/// What an item's folders take, with `at least` where one was only counted in part.
fn folders_text(item: &StorageItem) -> String {
    if item.folders.is_empty() {
        return "-".to_string();
    }
    let bytes: u64 = item.folders.iter().map(|folder| folder.bytes).sum();
    let partial = item.folders.iter().any(|folder| !folder.complete);
    if partial {
        format!("at least {}", human_size(bytes))
    } else {
        human_size(bytes)
    }
}

/// `~/.cache/uv  cache, at least 1.8 GB (shared with snap:uv)`.
fn folder_text(folder: &StorageFolder, home: &Path) -> String {
    let size = if folder.complete {
        human_size(folder.bytes)
    } else {
        format!("at least {}", human_size(folder.bytes))
    };
    let shared = if folder.shared_with.is_empty() {
        String::new()
    } else {
        format!(", shared with {}", folder.shared_with.join(", "))
    };
    format!(
        "{}  {}, {size}{shared}",
        tilde(&folder.path.to_string_lossy(), home),
        kind_text(folder.kind)
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use housekeeper_core::{LeftoverKind, STORAGE_SCHEMA, SourceId, SourceStorage, StorageItem};

    use super::*;

    fn storage() -> Storage {
        Storage {
            schema: STORAGE_SCHEMA,
            measured_at: 1_000,
            items: vec![
                StorageItem {
                    source: SourceId::new("dpkg"),
                    id: "big".into(),
                    name: "Big App".into(),
                    listed: true,
                    installed_bytes: Some(2_000_000),
                    last_sign: Some(LastSign {
                        at: 1_796_688_000,
                        from: SignFrom::Documents,
                    }),
                    folders: vec![
                        StorageFolder {
                            path: PathBuf::from("/home/u/.cache/big"),
                            kind: LeftoverKind::Cache,
                            bytes: 1_500_000,
                            complete: false,
                            last_written: None,
                            shared_with: vec!["snap:big".into()],
                        },
                        StorageFolder {
                            path: PathBuf::from("/home/u/.config/big"),
                            kind: LeftoverKind::Config,
                            bytes: 500,
                            complete: true,
                            last_written: None,
                            shared_with: Vec::new(),
                        },
                    ],
                    total_bytes: 3_500_500,
                },
                StorageItem {
                    source: SourceId::new("dpkg"),
                    id: "small".into(),
                    name: "small".into(),
                    listed: false,
                    installed_bytes: None,
                    last_sign: None,
                    folders: vec![StorageFolder {
                        path: PathBuf::from("/home/u/.config/small"),
                        kind: LeftoverKind::Config,
                        bytes: 10,
                        complete: true,
                        last_written: None,
                        shared_with: Vec::new(),
                    }],
                    total_bytes: 10,
                },
            ],
            sources: vec![SourceStorage {
                id: SourceId::new("dpkg"),
                label: "Debian packages".into(),
                items: 3,
                installed_bytes: Some(2_000_000),
                folders_bytes: 1_500_510,
            }],
            installed_bytes: 2_000_000,
            folders_bytes: 1_500_510,
            unmeasured: 1,
            warnings: Vec::new(),
        }
    }

    fn render_to_strings(view: &View) -> (String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        render(
            &storage(),
            view,
            Path::new("/home/u"),
            1_000 + 7_200,
            &mut out,
            &mut err,
        )
        .unwrap();
        (String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
    }

    #[test]
    fn it_gives_the_totals_each_source_and_the_biggest_items() {
        let (out, err) = render_to_strings(&View {
            limit: Some(1),
            folders: false,
            stored: false,
        });
        assert!(out.starts_with("Installed items take 2.0 MB in their own files and 1.5 MB in the folders"));
        assert!(out.contains("3.5 MB in all."));
        assert!(out.contains("Of the own files, 2.0 MB are the apps and tools `housekeeper list` shows"));
        assert!(out.contains("and 0 B are libraries, runtimes and other components."));
        assert!(out.contains("Debian packages  3      2.0 MB     1.5 MB   3.5 MB"));
        assert!(out.contains("The 1 biggest of 2 items (`--all` lists every one):"));
        assert!(out.contains("Big App  2.0 MB     at least 1.5 MB  3.5 MB  2026-12-08 (a document)  dpkg:big"));
        assert!(!out.contains("dpkg:small"), "only the biggest one is listed");
        assert!(err.contains("1 item no source reports a size for"));
        assert!(!err.contains("Measured"), "a fresh result says nothing of its age");
    }

    #[test]
    fn it_lists_every_item_and_their_folders_when_asked_and_says_how_old_a_stored_result_is() {
        let (out, err) = render_to_strings(&View {
            limit: None,
            folders: true,
            stored: true,
        });
        assert!(
            out.contains("small    unknown"),
            "an unknown size is said, not shown as 0"
        );
        assert!(out.contains("  ~/.cache/big  cache, at least 1.5 MB, shared with snap:big"));
        assert!(out.contains("  ~/.config/big  settings, 500 B"));
        assert!(err.contains("Measured 2 hours ago; `housekeeper storage` measures again."));
    }
}

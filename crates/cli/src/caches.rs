//! `housekeeper caches`: what package managers and programs keep downloaded and rebuild (plan 10.3, D69).

use std::io::{self, Write};
use std::path::Path;

use housekeeper_core::{Cache, CacheKind, Caches, Clean};

use crate::env::tilde;
use crate::table::human_size;
use crate::updates::ago;

/// How many caches are listed unless `--all` or `--limit` says otherwise.
pub const DEFAULT_LIMIT: usize = 15;

/// The `limit` biggest caches (all with `None`), each with its size, where it is and what cleaning it does, ticked ones
/// marked; what to do with them goes to `err`.
pub fn render(
    caches: &Caches,
    limit: Option<usize>,
    home: &Path,
    now: i64,
    out: &mut impl Write,
    err: &mut impl Write,
) -> io::Result<()> {
    if caches.entries.is_empty() {
        writeln!(out, "No cache was found.")?;
    } else {
        let total: u64 = caches.entries.iter().map(Cache::bytes).sum();
        let ticked: u64 = caches.entries.iter().filter(|c| c.selected).map(Cache::bytes).sum();
        writeln!(
            out,
            "{} take {} in all; {} of it is ticked, which `housekeeper caches --clean` cleans.",
            crate::count(caches.entries.len(), "cache"),
            human_size(total),
            human_size(ticked),
        )?;
        writeln!(out)?;
        let listed = limit.map_or(caches.entries.len(), |limit| limit.min(caches.entries.len()));
        for cache in &caches.entries[..listed] {
            writeln!(out, "{}", headline(cache, now))?;
            for folder in &cache.folders {
                writeln!(out, "      {}", tilde(&folder.path.to_string_lossy(), home))?;
            }
            writeln!(out, "      {}", how(cache))?;
        }
        if listed < caches.entries.len() {
            let rest = &caches.entries[listed..];
            writeln!(
                out,
                "\nand {} more caches, {}, {} of them ticked (`--all` lists every one).",
                rest.len(),
                human_size(rest.iter().map(Cache::bytes).sum()),
                rest.iter().filter(|cache| cache.selected).count(),
            )?;
        }
        writeln!(
            err,
            "\n`housekeeper caches --clean` cleans the ticked ones; `--which all` cleans every cache listed; naming \
             caches (`caches npm --clean`) cleans just those. Folders go to the Trash, which still holds the space \
             until it is emptied."
        )?;
    }
    for warning in &caches.warnings {
        writeln!(err, "warning: {warning}")?;
    }
    Ok(())
}

/// `[x] npm  983.0 MB  npm's download cache`.
fn headline(cache: &Cache, now: i64) -> String {
    let size = if cache.complete() {
        human_size(cache.bytes())
    } else {
        format!("at least {}", human_size(cache.bytes()))
    };
    let mark = if cache.selected { "[x]" } else { "[ ]" };
    let mut text = format!("{mark} {}  {size}  {}", cache.id, cache.label);
    if cache.kind == CacheKind::Unnamed {
        text.push_str("; no installed app is named after it");
        match cache.last_written {
            Some(at) => text.push_str(&format!(", last written {}", ago(at, now))),
            None => text.push_str(", when it was last written is not known"),
        }
    }
    text
}

/// What cleaning it does.
fn how(cache: &Cache) -> String {
    match &cache.clean {
        Clean::Trash => "goes to the Trash".to_string(),
        Clean::Tool { argv, .. } => {
            let keeps = cache
                .keeps
                .as_ref()
                .map_or_else(String::new, |keeps| format!("; it keeps {keeps}"));
            format!(
                "emptied with `{}` as root, by Housekeeper's helper (asks for your password){keeps}",
                argv.join(" ")
            )
        }
    }
}

/// What `--clean` is about to do to `cache`, one line a folder or command.
pub fn plan(cache: &Cache) -> Vec<String> {
    match &cache.clean {
        Clean::Trash => cache
            .folders
            .iter()
            .map(|folder| format!("move {} to the Trash", folder.path.display()))
            .collect(),
        Clean::Tool { argv, .. } => vec![format!("run `{}` as root", argv.join(" "))],
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use housekeeper_core::{Leftover, LeftoverKind};

    use super::*;

    fn cache(id: &str, kind: CacheKind, clean: Clean, bytes: u64, selected: bool) -> Cache {
        Cache {
            id: id.into(),
            kind,
            label: format!("{id}'s cache"),
            folders: vec![Leftover {
                path: PathBuf::from(format!("/home/u/.cache/{id}")),
                kind: LeftoverKind::Cache,
                size_bytes: Some(bytes),
                size_complete: true,
                also_used_by: Vec::new(),
                unseen_copies: false,
                identity: None,
            }],
            clean,
            last_written: (kind == CacheKind::Unnamed).then_some(1_000),
            keeps: None,
            selected,
        }
    }

    #[test]
    fn each_cache_says_what_it_takes_whether_it_is_ticked_and_what_cleaning_does() {
        let caches = Caches {
            entries: vec![
                cache(
                    "apt",
                    CacheKind::PackageManager,
                    Clean::Tool {
                        tool: "apt".into(),
                        argv: vec!["apt-get".into(), "clean".into()],
                    },
                    700_000_000,
                    true,
                ),
                cache("ghost", CacheKind::Unnamed, Clean::Trash, 100_000_000, false),
            ],
            warnings: Vec::new(),
        };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        render(
            &caches,
            None,
            Path::new("/home/u"),
            1_000 + 3 * 86_400,
            &mut out,
            &mut err,
        )
        .unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(
            out.starts_with("2 caches take 800.0 MB in all; 700.0 MB of it is ticked"),
            "{out}"
        );
        assert!(out.contains("[x] apt  700.0 MB  apt's cache\n"), "{out}");
        assert!(out.contains("emptied with `apt-get clean` as root"), "{out}");
        assert!(
            out.contains(
                "[ ] ghost  100.0 MB  ghost's cache; no installed app is named after it, last written 3 days ago"
            ),
            "{out}"
        );
        assert!(out.contains("      ~/.cache/ghost\n      goes to the Trash"), "{out}");
    }
}

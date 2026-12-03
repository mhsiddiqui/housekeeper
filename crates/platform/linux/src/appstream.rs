//! AppStream: the catalog entry an app installs about itself (`/usr/share/metainfo/*.metainfo.xml`), of which only the
//! component ID and the launchers it names are read; and the release notes in a catalog's components (D61).
//!
//! Files live in `metainfo/` (and the older `appdata/`) under `$XDG_DATA_HOME` and each `$XDG_DATA_DIRS` entry. The
//! format is simple and stable, so it is scanned for the elements read instead of parsed as general XML.

use std::path::{Path, PathBuf};

use housekeeper_core::text::utc_timestamp;
use housekeeper_core::{Cmd, FileType, Host, Metainfo, ScanContext, SourceError};

use crate::formats::path_arg;

use crate::xdg::data_dirs;
use crate::xml::{attribute, tagged, unescape, without_comments};

/// Every metainfo file with a component ID. Unreadable files are warnings.
pub(crate) fn metainfo(host: &Host, scan: &ScanContext<'_>) -> Vec<Metainfo> {
    let mut found = Vec::new();
    for base in data_dirs(host) {
        for dir in ["metainfo", "appdata"].map(|name| base.join(name)) {
            let entries = match host.read_dir(&dir) {
                Ok(entries) => entries,
                Err(error) => {
                    scan.warn(error.to_string());
                    continue;
                }
            };
            for entry in entries {
                if !matches!(entry.file_type, Some(FileType::File { .. })) || !entry.name.ends_with(".xml") {
                    continue;
                }
                match host.read_to_string(&entry.path) {
                    Ok(text) => {
                        if let Some((id, launchables)) = parse(&text) {
                            found.push(Metainfo {
                                id,
                                path: entry.path,
                                launchables,
                            });
                        }
                    }
                    Err(error) => scan.warn(error.to_string()),
                }
            }
        }
    }
    found
}

/// The component's ID (the first `<id>` element, which comes before any `<provides>` or `<replaces>` IDs) and its
/// desktop launchables. `None` without an ID.
fn parse(text: &str) -> Option<(String, Vec<String>)> {
    let text = without_comments(text);
    let (_, id) = tagged(&text, "id").next()?;
    let id = unescape(id.trim());
    if id.is_empty() {
        return None;
    }
    let launchables = tagged(&text, "launchable")
        .filter(|(attributes, _)| attribute(attributes, "type") == Some("desktop-id"))
        .map(|(_, body)| unescape(body.trim()))
        .filter(|launchable| !launchable.is_empty())
        .collect();
    Some((id, launchables))
}

/// Most releases whose notes are shown when the installed one is not among them.
const RELEASES: usize = 10;

/// Which component of a catalog to read.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Component<'a> {
    /// The app with this ID (or `ID.desktop`, as older catalogs name apps): Flatpak remotes' catalogs.
    Id(&'a str),
    /// The app the distribution package of this name ships (`<pkgname>`): the distribution's catalogs.
    Package(&'a str),
}

/// The release notes in `catalog` of `component` from `available` (the newest release when the catalog does not list
/// it) down to the release after `installed`, at most [`RELEASES`]: each `version (date)` and its description as plain
/// text, or that it has none. `None` when the catalog has no such component or no newer release.
pub(crate) fn release_notes(
    catalog: &str,
    component: Component<'_>,
    installed: Option<&str>,
    available: &str,
) -> Option<String> {
    let component = find(catalog, component)?;
    let (_, releases) = tagged(component, "releases").next()?;
    let releases: Vec<(String, &str, &str)> = releases_of(releases)
        .into_iter()
        .filter_map(|(attributes, body)| Some((unescape(attribute(attributes, "version")?), attributes, body)))
        .collect();
    let from = releases
        .iter()
        .position(|(version, ..)| version == available)
        .unwrap_or(0);
    let mut notes = Vec::new();
    for (version, attributes, body) in releases.iter().skip(from).take(RELEASES) {
        if Some(version.as_str()) == installed {
            break;
        }
        let date = attribute(attributes, "timestamp")
            .and_then(|secs| secs.parse::<i64>().ok())
            .map(|secs| utc_timestamp(secs)[..10].to_string())
            .or_else(|| attribute(attributes, "date").map(unescape));
        let heading = match date {
            Some(date) => format!("{version} ({date})"),
            None => version.clone(),
        };
        let description = tagged(body, "description")
            .find(|(attributes, _)| attribute(attributes, "xml:lang").is_none())
            .map(|(_, markup)| markup_text(markup))
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| "(no notes for this release)".to_string());
        notes.push(format!("{heading}\n{description}"));
    }
    (!notes.is_empty()).then(|| notes.join("\n\n"))
}

/// The release notes of the app the distribution package `package` ships, from the first of `catalogs` (AppStream
/// XML files, gzipped or not) that has them; versions as [`release_notes`] takes them, without epoch or release.
pub(crate) fn catalog_notes(
    host: &Host,
    catalogs: &[PathBuf],
    package: &str,
    installed: Option<&str>,
    available: &str,
) -> Result<Option<String>, SourceError> {
    for path in catalogs {
        let catalog = if path.extension().is_some_and(|extension| extension == "gz") {
            host.run_ok(&Cmd::new("gzip").args(["-dc".to_string(), path_arg(host, path)]))?
        } else {
            match host.read_optional(path)? {
                Some(catalog) => catalog,
                None => continue,
            }
        };
        if let Some(notes) = release_notes(&catalog, Component::Package(package), installed, available) {
            return Ok(Some(notes));
        }
    }
    Ok(None)
}

/// The AppStream catalogs (`*.xml`, `*.xml.gz`) in `dir`; none when it does not exist.
pub(crate) fn catalogs_in(host: &Host, dir: &Path) -> Result<Vec<PathBuf>, SourceError> {
    if !host.exists(dir) {
        return Ok(Vec::new());
    }
    let mut found: Vec<PathBuf> = host
        .read_dir(dir)?
        .into_iter()
        .filter(|entry| entry.name.ends_with(".xml") || entry.name.ends_with(".xml.gz"))
        .map(|entry| entry.path)
        .collect();
    found.sort();
    Ok(found)
}

/// A distribution package's version as its app's upstream names it: without the epoch (`1:`) and the package's own
/// release (`-1`, `-1.2`).
pub(crate) fn upstream_version(version: &str) -> &str {
    let version = match version.split_once(':') {
        Some((epoch, rest)) if epoch.chars().all(|c| c.is_ascii_digit()) => rest,
        _ => version,
    };
    version.rsplit_once('-').map_or(version, |(upstream, _)| upstream)
}

/// The text of the `<component>` `which` names.
fn find<'c>(catalog: &'c str, which: Component<'_>) -> Option<&'c str> {
    let tags = match which {
        Component::Id(id) => vec![format!("<id>{id}</id>"), format!("<id>{id}.desktop</id>")],
        Component::Package(name) => vec![format!("<pkgname>{name}</pkgname>")],
    };
    let at = tags.iter().find_map(|tag| catalog.find(tag.as_str()))?;
    let start = catalog[..at].rfind("<component")?;
    let end = catalog[at..].find("</component>").map_or(catalog.len(), |end| at + end);
    Some(&catalog[start..end])
}

/// `(attributes, body)` of each `<release …>` in `releases`, with or without a body of its own.
fn releases_of(releases: &str) -> Vec<(&str, &str)> {
    let mut found = Vec::new();
    let mut rest = releases;
    while let Some(start) = rest.find("<release") {
        let after = &rest[start + "<release".len()..];
        let Some(end) = after.find('>') else {
            break;
        };
        let attributes = &after[..end];
        rest = &after[end + 1..];
        if !attributes.starts_with(char::is_whitespace) {
            continue;
        }
        if let Some(attributes) = attributes.strip_suffix('/') {
            found.push((attributes, ""));
        } else {
            let body_end = rest.find("</release>").unwrap_or(rest.len());
            found.push((attributes, &rest[..body_end]));
            rest = &rest[body_end..];
        }
    }
    found
}

/// An AppStream description (`<p>`, `<ul>`/`<ol>` with `<li>`, inline `<em>` and `<code>`) as plain text: paragraphs
/// apart by a blank line, list items as `- …` lines.
fn markup_text(markup: &str) -> String {
    let mut blocks: Vec<(bool, String)> = Vec::new();
    let mut current = String::new();
    let mut item = false;
    let mut rest = markup;
    let mut flush = |current: &mut String, item: bool| {
        let text = unescape(&current.split_whitespace().collect::<Vec<_>>().join(" "));
        if !text.is_empty() {
            blocks.push((item, text));
        }
        current.clear();
    };
    while let Some(start) = rest.find('<') {
        current.push_str(&rest[..start]);
        let Some(end) = rest[start..].find('>') else {
            break;
        };
        let tag = rest[start + 1..start + end].trim_start_matches('/');
        let name = tag
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or_default();
        if matches!(name, "p" | "li" | "ul" | "ol") {
            flush(&mut current, item);
            item = name == "li" && !rest[start + 1..].starts_with('/');
        }
        rest = &rest[start + end + 1..];
    }
    current.push_str(rest);
    flush(&mut current, item);
    let mut text = String::new();
    for (n, (item, block)) in blocks.iter().enumerate() {
        if n > 0 {
            text.push_str(if *item && blocks[n - 1].0 { "\n" } else { "\n\n" });
        }
        if *item {
            text.push_str("- ");
        }
        text.push_str(block);
    }
    text
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use housekeeper_core::testing::{FakeRunner, Fixture, HOME};
    use std::path::PathBuf;

    /// The shape of GNOME Papers' file: comments first, an `<id>` inside `<replaces>` further down.
    const PAPERS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!-- <id>not.this.one</id> -->
<component type="desktop-application">
  <id>org.gnome.Papers</id>
  <developer id="org.gnome"><name>The GNOME Project</name></developer>
  <launchable type="desktop-id">org.gnome.Papers.desktop</launchable>
  <launchable type="url">https://example.org/</launchable>
  <replaces>
    <id>papers.desktop</id>
  </replaces>
</component>
"#;

    #[test]
    fn reads_the_component_id_and_its_desktop_launchers() {
        assert_eq!(
            parse(PAPERS),
            Some(("org.gnome.Papers".into(), vec!["org.gnome.Papers.desktop".into()]))
        );
        assert_eq!(
            parse("<component><identifier>x</identifier><id> com.example.A&amp;B </id></component>"),
            Some(("com.example.A&B".into(), Vec::new()))
        );
        assert_eq!(parse("<component><name>No id</name></component>"), None);
        assert_eq!(parse("<component><id/></component>"), None);
    }

    #[test]
    fn reads_metainfo_and_appdata_under_every_data_dir() {
        let fixture = Fixture::new();
        fixture.file("/usr/share/metainfo/org.gnome.Papers.metainfo.xml", PAPERS);
        fixture.file(
            "/usr/share/appdata/old.appdata.xml",
            "<component><id>org.example.Old</id></component>",
        );
        fixture.file("/usr/share/metainfo/README", "not metainfo");
        fixture.file(
            &format!("{HOME}/.local/share/metainfo/mine.metainfo.xml"),
            "<component><id>org.example.Mine</id></component>",
        );
        let host = fixture.host(FakeRunner::new());

        let context = ScanContext::default();
        let found = metainfo(&host, &context);
        let ids: Vec<(&str, PathBuf)> = found.iter().map(|m| (m.id.as_str(), m.path.clone())).collect();
        assert_eq!(
            ids,
            [
                (
                    "org.example.Mine",
                    PathBuf::from(format!("{HOME}/.local/share/metainfo/mine.metainfo.xml"))
                ),
                (
                    "org.gnome.Papers",
                    PathBuf::from("/usr/share/metainfo/org.gnome.Papers.metainfo.xml")
                ),
                ("org.example.Old", PathBuf::from("/usr/share/appdata/old.appdata.xml")),
            ]
        );
        assert!(context.into_warnings().is_empty());
    }

    /// The shape of Flathub's catalog data (`appstream.xml`): one component per app, its releases newest first, some
    /// with a description (and translations of it), some without.
    pub(crate) const CATALOG: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<components version="0.8" origin="flatpak">
  <component type="desktop-application">
    <id>app.drey.Elastic</id>
    <description><p>Design spring animations</p></description>
    <releases>
      <release timestamp="1776643200" type="stable" version="1.0.3">
        <description>
          <p>Minor fixes &amp; tweaks</p>
          <p>Updated translations:</p>
          <ul>
            <li>Serbian</li>
            <li>French</li>
          </ul>
        </description>
        <description xml:lang="de"><p>Kleine Korrekturen</p></description>
      </release>
      <release timestamp="1773792000" type="stable" version="1.0.2"/>
      <release timestamp="1760832000" type="stable" version="1.0.1">
        <description><p>Updated   <em>icons</em></p></description>
      </release>
    </releases>
  </component>
  <component type="desktop-application">
    <id>org.godotengine.Godot.desktop</id>
    <pkgname>godot</pkgname>
    <releases>
      <release timestamp="1787011200" type="stable" version="4.7.2"/>
    </releases>
  </component>
</components>
"#;

    #[test]
    fn release_notes_are_the_releases_newer_than_the_installed_one_as_plain_text() {
        let elastic = Component::Id("app.drey.Elastic");
        assert_eq!(
            release_notes(CATALOG, elastic, Some("1.0.1"), "1.0.3").unwrap(),
            "1.0.3 (2026-04-20)\nMinor fixes & tweaks\n\nUpdated translations:\n\n- Serbian\n- French\n\n\
             1.0.2 (2026-03-18)\n(no notes for this release)"
        );
        // The update the check found is older than the catalog's newest release.
        assert_eq!(
            release_notes(CATALOG, elastic, Some("1.0.1"), "1.0.2").unwrap(),
            "1.0.2 (2026-03-18)\n(no notes for this release)"
        );
        // An ID with the older `.desktop` suffix, or the package that ships it; an installed version the catalog
        // does not list.
        for godot in [Component::Id("org.godotengine.Godot"), Component::Package("godot")] {
            assert_eq!(
                release_notes(CATALOG, godot, Some("4.6"), "4.7.2").unwrap(),
                "4.7.2 (2026-08-18)\n(no notes for this release)"
            );
        }
        assert_eq!(release_notes(CATALOG, elastic, Some("1.0.3"), "1.0.3"), None);
        assert_eq!(
            release_notes(CATALOG, Component::Id("org.example.Missing"), None, "1"),
            None
        );
        assert_eq!(upstream_version("1:51.1-1.2"), "51.1");
    }
}

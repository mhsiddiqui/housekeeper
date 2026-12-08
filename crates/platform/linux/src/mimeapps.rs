//! Which app opens each kind of file and link on Linux (decision D71), read as the MIME applications specification
//! says: the `mimeapps.list` files in order of importance, then the menu's own `mimeinfo.cache`.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;

use housekeeper_core::host::sha256_of;
use housekeeper_core::{Action, Actor, DefaultHow, DefaultPlan, Host, RawDefault, Step};

use crate::keyfile::{self, Group};
use crate::startup::desktops;
use crate::xdg::data_dirs;

/// `$XDG_CONFIG_DIRS` when it is not set.
const DEFAULT_CONFIG_DIRS: &str = "/etc/xdg";

/// One `mimeapps.list`.
struct List {
    file: PathBuf,
    default: BTreeMap<String, Vec<String>>,
    added: BTreeMap<String, Vec<String>>,
    removed: BTreeMap<String, Vec<String>>,
}

/// The files that say which app opens what, most important first: for the current desktop `<desktop>-mimeapps.list`
/// and then `mimeapps.list` in the user's config folder, each of `$XDG_CONFIG_DIRS`, the user's data folder's
/// `applications` (deprecated, still read) and each of `$XDG_DATA_DIRS`'.
fn files(host: &Host) -> Vec<PathBuf> {
    let desktops = desktops(host);
    let config_dirs = host
        .var("XDG_CONFIG_DIRS")
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or(DEFAULT_CONFIG_DIRS);
    let mut folders: Vec<PathBuf> = vec![host.dir_from_var("XDG_CONFIG_HOME", ".config")];
    folders.extend(
        config_dirs
            .split(':')
            .filter(|dir| dir.starts_with('/'))
            .map(PathBuf::from),
    );
    folders.extend(data_dirs(host).into_iter().map(|dir| dir.join("applications")));
    let mut files = Vec::new();
    for folder in folders {
        for desktop in &desktops {
            files.push(folder.join(format!("{desktop}-mimeapps.list")));
        }
        files.push(folder.join("mimeapps.list"));
    }
    let mut seen = HashSet::new();
    files.retain(|file| seen.insert(file.clone()));
    files
}

fn read_list(host: &Host, file: PathBuf) -> Option<List> {
    let text = host.read_optional(&file).ok().flatten()?;
    let groups = keyfile::parse(&text);
    let map = |name: &str| -> BTreeMap<String, Vec<String>> {
        keyfile::group(&groups, name).map(by_type).unwrap_or_default()
    };
    Some(List {
        default: map("Default Applications"),
        added: map("Added Associations"),
        removed: map("Removed Associations"),
        file,
    })
}

fn by_type(group: &Group) -> BTreeMap<String, Vec<String>> {
    group
        .entries
        .iter()
        .map(|(mime, _)| (mime.clone(), group.list(mime).into_iter().map(str::to_string).collect()))
        .collect()
}

/// Every type some file chooses an app for or some app says it opens, with the app that opens it now (the first the
/// most important file that chooses one names and that is installed, else the first app that says it opens the type)
/// and the others.
pub(crate) fn defaults(host: &Host) -> Vec<RawDefault> {
    let lists: Vec<List> = files(host)
        .into_iter()
        .filter_map(|file| read_list(host, file))
        .collect();
    let installed = |id: &str| {
        data_dirs(host)
            .iter()
            .any(|dir| host.exists(dir.join("applications").join(id)))
    };

    // The apps that say they open a type: the menu's cache (`[MIME Cache]` in each data folder's `applications`).
    let mut cached: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for dir in data_dirs(host) {
        let Some(text) = host
            .read_optional(dir.join("applications/mimeinfo.cache"))
            .ok()
            .flatten()
        else {
            continue;
        };
        let groups = keyfile::parse(&text);
        if let Some(cache) = keyfile::group(&groups, "MIME Cache") {
            for (mime, ids) in by_type(cache) {
                let ids_for = cached.entry(mime).or_default();
                for id in ids {
                    if !ids_for.contains(&id) {
                        ids_for.push(id);
                    }
                }
            }
        }
    }

    let mut mimes: BTreeSet<&str> = cached.keys().map(String::as_str).collect();
    for list in &lists {
        mimes.extend(list.default.keys().map(String::as_str));
        mimes.extend(list.added.keys().map(String::as_str));
    }

    mimes
        .into_iter()
        .map(|mime| {
            let mut app = None;
            let mut how = None;
            let mut candidates: Vec<String> = Vec::new();
            let mut removed: HashSet<&str> = HashSet::new();
            for list in &lists {
                if app.is_none() {
                    if let Some(id) = list
                        .default
                        .get(mime)
                        .into_iter()
                        .flatten()
                        .find(|id| installed(id.as_str()))
                    {
                        app = Some(id.clone());
                        how = Some(DefaultHow::Chosen {
                            file: list.file.clone(),
                            user: list.file.starts_with(host.home()),
                        });
                    }
                }
                for id in list.added.get(mime).into_iter().flatten() {
                    if !removed.contains(id.as_str()) && !candidates.contains(id) {
                        candidates.push(id.clone());
                    }
                }
                removed.extend(list.removed.get(mime).into_iter().flatten().map(String::as_str));
            }
            for id in cached.get(mime).into_iter().flatten() {
                if !removed.contains(id.as_str()) && !candidates.contains(id) {
                    candidates.push(id.clone());
                }
            }
            candidates.retain(|id| installed(id));
            if app.is_none() {
                if let Some(first) = candidates.first() {
                    app = Some(first.clone());
                    how = Some(DefaultHow::First);
                }
            }
            let others = candidates.into_iter().filter(|id| Some(id) != app.as_ref()).collect();
            RawDefault {
                mime: mime.to_string(),
                app,
                how,
                others,
            }
        })
        .collect()
}

/// The steps that make `app` the default for `mime` (D72): the user's `mimeapps.list` with `mime=app;` under
/// `[Default Applications]`, as `xdg-mime default` writes it, and `app` taken off the type's `[Removed Associations]`;
/// every other line stays as it is. The change keeps a copy of the file first.
pub(crate) fn plan(host: &Host, mime: &str, app: &str) -> Result<DefaultPlan, String> {
    if !is_mime_type(mime) {
        return Err(format!(
            "{mime:?} is not a MIME type (`text/html`, `x-scheme-handler/https`)"
        ));
    }
    if !app.ends_with(".desktop") || app.contains(['/', ';', ' ']) {
        return Err(format!("{app:?} is not a desktop entry ID (`firefox.desktop`)"));
    }
    let Some(entry) = data_dirs(host)
        .into_iter()
        .find_map(|dir| host.read_optional(dir.join("applications").join(app)).ok().flatten())
    else {
        return Err(format!("{app} is not installed"));
    };
    let groups = keyfile::parse(&entry);
    let says = keyfile::group(&groups, "Desktop Entry").is_some_and(|group| group.list("MimeType").contains(&mime));
    let mut cautions = Vec::new();
    if !says {
        cautions.push(format!("{app} does not say it opens {mime}, so it may not be able to"));
    }
    let file = host.dir_from_var("XDG_CONFIG_HOME", ".config").join("mimeapps.list");
    let text = host.read_optional(&file).map_err(|e| e.to_string())?;
    let new = choose(text.as_deref().unwrap_or(""), mime, app);
    Ok(DefaultPlan {
        steps: vec![Step {
            by: Actor::User,
            action: Action::ReplaceFile {
                path: file,
                contents: new,
                sha256: text.as_deref().map(|text| sha256_of(text.as_bytes())),
            },
        }],
        cautions,
    })
}

/// A type as `type/subtype`, with the characters the specification allows in each.
fn is_mime_type(mime: &str) -> bool {
    let part = |part: &str| {
        part.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '!' | '#' | '$' | '&' | '^' | '_' | '.' | '+' | '-'))
    };
    mime.split_once('/')
        .is_some_and(|(kind, subtype)| part(kind) && part(subtype))
}

/// `text` (a `mimeapps.list`) with `mime=app;` as the type's one entry under `[Default Applications]`, and `app` off the
/// type's `[Removed Associations]`. Comments, other groups and other lines are kept as they are.
fn choose(text: &str, mime: &str, app: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut group = String::new();
    let mut default_at: Option<usize> = None;
    let mut last_default_line: Option<usize> = None;
    let key_of = |line: &str| line.split_once('=').map(|(key, _)| key.trim_end().to_string());
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(name) = trimmed.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
            group = name.to_string();
            out.push(line.to_string());
            if group == "Default Applications" {
                last_default_line = Some(out.len() - 1);
            }
            continue;
        }
        if group == "Default Applications" && !trimmed.is_empty() && !trimmed.starts_with('#') {
            if key_of(trimmed).as_deref() == Some(mime) {
                if default_at.is_none() {
                    out.push(format!("{mime}={app};"));
                    default_at = Some(out.len() - 1);
                }
                continue;
            }
            out.push(line.to_string());
            last_default_line = Some(out.len() - 1);
            continue;
        }
        if group == "Removed Associations" && key_of(trimmed).as_deref() == Some(mime) {
            let kept: Vec<&str> = keyfile::split_list(trimmed.split_once('=').map_or("", |(_, value)| value))
                .into_iter()
                .filter(|id| *id != app)
                .collect();
            if !kept.is_empty() {
                out.push(format!("{mime}={};", kept.join(";")));
            }
            continue;
        }
        out.push(line.to_string());
    }
    if default_at.is_none() {
        match last_default_line {
            Some(at) => out.insert(at + 1, format!("{mime}={app};")),
            None => {
                if out.last().is_some_and(|line| !line.trim().is_empty()) {
                    out.push(String::new());
                }
                out.push("[Default Applications]".to_string());
                out.push(format!("{mime}={app};"));
            }
        }
    }
    let mut text = out.join("\n");
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use housekeeper_core::testing::{FakeRunner, Fixture, HOME};

    use super::*;

    fn entry(fixture: &Fixture, id: &str) {
        fixture.file(
            &format!("/usr/share/applications/{id}"),
            "[Desktop Entry]\nType=Application\nName=X\nExec=x\n",
        );
    }

    fn of<'a>(found: &'a [RawDefault], mime: &str) -> &'a RawDefault {
        found.iter().find(|d| d.mime == mime).unwrap()
    }

    #[test]
    fn the_most_important_file_that_names_an_installed_app_decides_and_otherwise_the_first_that_says_it_can() {
        let fixture = Fixture::new();
        for id in [
            "firefox.desktop",
            "chromium.desktop",
            "evince.desktop",
            "okular.desktop",
        ] {
            entry(&fixture, id);
        }
        fixture
            .file(
                &format!("{HOME}/.config/mimeapps.list"),
                "[Default Applications]\nx-scheme-handler/https=uninstalled.desktop;chromium.desktop;\n\
                 [Removed Associations]\napplication/pdf=evince.desktop;\n",
            )
            .file(
                "/usr/share/applications/mimeapps.list",
                "[Default Applications]\nx-scheme-handler/https=firefox.desktop;\ntext/html=firefox.desktop;\n",
            )
            .file(
                "/usr/share/applications/mimeinfo.cache",
                "[MIME Cache]\nx-scheme-handler/https=firefox.desktop;chromium.desktop;\ntext/html=firefox.desktop;\n\
                 application/pdf=evince.desktop;okular.desktop;\n",
            );
        let host = fixture.host_with_vars(FakeRunner::new(), &[("XDG_CURRENT_DESKTOP", "GNOME")]);
        let found = defaults(&host);

        let https = of(&found, "x-scheme-handler/https");
        assert_eq!(
            https.app.as_deref(),
            Some("chromium.desktop"),
            "the user's file skips what is not installed"
        );
        assert!(
            matches!(&https.how, Some(DefaultHow::Chosen { file, user: true }) if file.ends_with(".config/mimeapps.list"))
        );
        assert_eq!(https.others, ["firefox.desktop"]);
        let html = of(&found, "text/html");
        assert_eq!(html.app.as_deref(), Some("firefox.desktop"));
        assert!(
            matches!(&html.how, Some(DefaultHow::Chosen { file, user: false }) if file.ends_with("applications/mimeapps.list"))
        );
        // Nobody chose a PDF viewer; the user removed evince's association, so the first left is okular.
        let pdf = of(&found, "application/pdf");
        assert_eq!(
            (pdf.app.as_deref(), &pdf.how),
            (Some("okular.desktop"), &Some(DefaultHow::First))
        );
        assert!(pdf.others.is_empty());
    }

    #[test]
    fn choosing_replaces_the_types_entry_keeps_everything_else_and_creates_what_is_missing() {
        let text = "# mine\n[Added Associations]\ntext/html=a.desktop;\n\n[Default Applications]\ntext/html=old.desktop;b.desktop;\n\
                    image/png=p.desktop;\n\n[Removed Associations]\ntext/html=new.desktop;x.desktop;\n";
        assert_eq!(
            choose(text, "text/html", "new.desktop"),
            "# mine\n[Added Associations]\ntext/html=a.desktop;\n\n[Default Applications]\ntext/html=new.desktop;\n\
             image/png=p.desktop;\n\n[Removed Associations]\ntext/html=x.desktop;\n"
        );
        // A type with no entry goes after the group's last entry; a missing group is added at the end.
        assert!(choose(text, "text/plain", "t.desktop").contains("image/png=p.desktop;\ntext/plain=t.desktop;\n"));
        assert_eq!(
            choose("[Added Associations]\na/b=c.desktop;\n", "text/html", "x.desktop"),
            "[Added Associations]\na/b=c.desktop;\n\n[Default Applications]\ntext/html=x.desktop;\n"
        );
        assert_eq!(
            choose("", "text/html", "x.desktop"),
            "[Default Applications]\ntext/html=x.desktop;\n"
        );
    }

    #[test]
    fn the_plan_writes_the_users_file_with_a_copy_kept_and_says_when_the_app_does_not_open_the_type() {
        let fixture = Fixture::new();
        fixture
            .file(
                "/usr/share/applications/viewer.desktop",
                "[Desktop Entry]\nType=Application\nName=V\nMimeType=image/png;\n",
            )
            .file(
                &format!("{HOME}/.config/mimeapps.list"),
                "[Default Applications]\nimage/png=old.desktop;\n",
            );
        let host = fixture.host_with_vars(FakeRunner::new(), &[("XDG_CURRENT_DESKTOP", "GNOME")]);

        let ok = plan(&host, "image/png", "viewer.desktop").unwrap();
        assert!(ok.cautions.is_empty());
        let [
            Step {
                action: Action::ReplaceFile { path, contents, sha256 },
                ..
            },
        ] = &ok.steps[..]
        else {
            panic!("one step: {ok:?}")
        };
        assert!(path.ends_with(".config/mimeapps.list") && sha256.is_some());
        assert_eq!(contents, "[Default Applications]\nimage/png=viewer.desktop;\n");

        let odd = plan(&host, "text/html", "viewer.desktop").unwrap();
        assert!(odd.cautions[0].contains("does not say it opens text/html"), "{odd:?}");
        assert!(
            plan(&host, "text/html", "missing.desktop")
                .unwrap_err()
                .contains("not installed")
        );
        assert!(
            plan(&host, "nonsense", "viewer.desktop")
                .unwrap_err()
                .contains("not a MIME type")
        );
        assert!(
            plan(&host, "text/html", "../x.desktop")
                .unwrap_err()
                .contains("not a desktop entry ID")
        );
    }

    #[test]
    fn a_desktops_own_file_comes_before_the_general_one() {
        let fixture = Fixture::new();
        entry(&fixture, "a.desktop");
        entry(&fixture, "b.desktop");
        fixture
            .file(
                &format!("{HOME}/.config/mimeapps.list"),
                "[Default Applications]\ntext/plain=a.desktop;\n",
            )
            .file(
                &format!("{HOME}/.config/gnome-mimeapps.list"),
                "[Default Applications]\ntext/plain=b.desktop;\n",
            );
        let host = fixture.host_with_vars(FakeRunner::new(), &[("XDG_CURRENT_DESKTOP", "GNOME")]);
        assert_eq!(of(&defaults(&host), "text/plain").app.as_deref(), Some("b.desktop"));
    }
}

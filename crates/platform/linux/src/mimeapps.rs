//! Which app opens each kind of file and link on Linux (decision D71), read as the MIME applications specification
//! says: the `mimeapps.list` files in order of importance, then the menu's own `mimeinfo.cache`.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;

use housekeeper_core::{DefaultHow, Host, RawDefault};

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

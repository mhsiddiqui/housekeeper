//! Where newer versions are published, looked up on the web (decision D61): PyPI for Python tools, crates.io's index
//! for Rust crates, a project's latest GitHub release, or a TOML file a project publishes its version in. Every
//! lookup goes through `Host::fetch` (HTTPS, cached with its `ETag`, rate limits respected).

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use housekeeper_core::history::unix_now;
use housekeeper_core::{Checked, DigestAlgorithm, Fetched, FileDigest, Host, Package, SourceError, Update};
use serde::Deserialize;

use crate::python::normalize_name;

/// Orders `1.10.0` after `1.9.2`: numeric runs compare as numbers, everything else as text.
pub(crate) fn compare_versions(a: &str, b: &str) -> Ordering {
    let parts = |s: &str| -> Vec<(u64, String)> {
        s.split(['.', '_', '-'])
            .map(|part| (part.parse().unwrap_or(0), part.to_string()))
            .collect()
    };
    parts(a).cmp(&parts(b))
}

/// The latest release of the project `name` on PyPI (`info.version`, which leaves pre-releases out); `None` when PyPI
/// has no such project.
pub(crate) fn pypi(host: &Host, name: &str) -> Result<Option<String>, SourceError> {
    #[derive(Deserialize)]
    struct Project {
        info: Info,
    }
    #[derive(Deserialize)]
    struct Info {
        version: String,
    }
    let url = format!("https://pypi.org/pypi/{}/json", normalize_name(name));
    let Fetched::Found(body) = host.fetch(&url)? else {
        return Ok(None);
    };
    let project: Project = serde_json::from_str(&body).map_err(|e| SourceError::parse(&url, e.to_string()))?;
    Ok(Some(project.info.version))
}

/// The newest version of the crate `name` in crates.io's index that is neither yanked nor a pre-release (`1.0.0-beta`);
/// `None` when the index has no such crate.
pub(crate) fn crates_io(host: &Host, name: &str) -> Result<Option<String>, SourceError> {
    #[derive(Deserialize)]
    struct Release {
        vers: String,
        #[serde(default)]
        yanked: bool,
    }
    let lower = name.to_ascii_lowercase();
    // The sparse index's layout (https://doc.rust-lang.org/cargo/reference/registry-index.html#index-files).
    let path = match lower.len() {
        1 => format!("1/{lower}"),
        2 => format!("2/{lower}"),
        3 => format!("3/{}/{lower}", &lower[..1]),
        _ => format!("{}/{}/{lower}", &lower[..2], &lower[2..4]),
    };
    let url = format!("https://index.crates.io/{path}");
    let Fetched::Found(body) = host.fetch(&url)? else {
        return Ok(None);
    };
    let mut newest: Option<String> = None;
    for line in body.lines().filter(|line| !line.trim().is_empty()) {
        let release: Release = serde_json::from_str(line).map_err(|e| SourceError::parse(&url, e.to_string()))?;
        if release.yanked || release.vers.contains('-') {
            continue;
        }
        if newest
            .as_deref()
            .is_none_or(|n| compare_versions(&release.vers, n) == Ordering::Greater)
        {
            newest = Some(release.vers);
        }
    }
    Ok(newest)
}

/// The version of the latest release of the GitHub repository `repo` (`owner/name`): its tag without `tag_prefix`;
/// `None` when the repository has no release.
pub(crate) fn github(host: &Host, repo: &str, tag_prefix: &str) -> Result<Option<String>, SourceError> {
    Ok(github_release(host, repo, None)?.map(|release| {
        let tag = release.tag.as_str();
        tag.strip_prefix(tag_prefix).unwrap_or(tag).to_string()
    }))
}

/// A GitHub release: its tag and its files.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct Release {
    #[serde(rename = "tag_name")]
    pub tag: String,
    /// The text the publisher wrote for the release (Markdown).
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

/// A file of a GitHub release.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct Asset {
    pub name: String,
    #[serde(rename = "browser_download_url")]
    pub url: String,
    /// The checksum GitHub gives for the file (`sha256:<hex>`), on files uploaded since mid-2025.
    #[serde(default)]
    pub digest: Option<String>,
}

/// The release of the GitHub repository `repo` (`owner/name`) tagged `tag`, or its latest release (pre-releases left
/// out, as GitHub does) without one; `None` when there is no such release.
pub(crate) fn github_release(host: &Host, repo: &str, tag: Option<&str>) -> Result<Option<Release>, SourceError> {
    let url = match tag {
        Some(tag) => format!("https://api.github.com/repos/{repo}/releases/tags/{tag}"),
        None => format!("https://api.github.com/repos/{repo}/releases/latest"),
    };
    let Fetched::Found(body) = host.fetch(&url)? else {
        return Ok(None);
    };
    let release = serde_json::from_str(&body).map_err(|e| SourceError::parse(&url, e.to_string()))?;
    Ok(Some(release))
}

/// The string under the top-level `key` of the TOML file at `url`; `None` when there is no such file.
pub(crate) fn toml_value(host: &Host, url: &str, key: &str) -> Result<Option<String>, SourceError> {
    let Fetched::Found(body) = host.fetch(url)? else {
        return Ok(None);
    };
    let table: toml::Table = toml::from_str(&body).map_err(|e| SourceError::parse(url, e.to_string()))?;
    match table.get(key).and_then(toml::Value::as_str) {
        Some(value) => Ok(Some(value.to_string())),
        None => Err(SourceError::parse(url, format!("no `{key}` string"))),
    }
}

/// A check made of one lookup per package: the updates found, and how many lookups failed. One failure is a warning;
/// all of them failing is the check failing.
#[derive(Default)]
pub(crate) struct Lookups {
    checked: Checked,
    asked: usize,
    failed: Vec<(String, SourceError)>,
}

impl Lookups {
    /// What the lookup for `package` found: its latest version, when newer than `installed`, is an update.
    pub fn found(&mut self, package: &Package, installed: &str, latest: Result<Option<String>, SourceError>) {
        self.asked += 1;
        match latest {
            Ok(Some(latest)) if compare_versions(&latest, installed) == Ordering::Greater => {
                let mut update = Update::of(package, latest);
                update.installed = Some(installed.to_string());
                self.checked.updates.push(update);
            }
            Ok(_) => {}
            Err(error) => self.failed.push((package.name.clone(), error)),
        }
    }

    /// What a lookup that decides for itself found: `Some(update)` when there is one.
    pub fn answered(&mut self, package: &Package, found: Result<Option<Update>, SourceError>) {
        self.asked += 1;
        match found {
            Ok(Some(update)) => self.checked.updates.push(update),
            Ok(None) => {}
            Err(error) => self.failed.push((package.name.clone(), error)),
        }
    }

    pub fn warn(&mut self, warning: String) {
        self.checked.warnings.push(warning);
    }

    /// What `package`'s lookup needed could not be found out (the installed version, for a script-installed tool).
    pub fn failed(&mut self, package: &Package, error: SourceError) {
        self.asked += 1;
        self.failed.push((package.name.clone(), error));
    }

    /// The check, made now; an error when every lookup failed.
    pub fn finish(mut self) -> Result<Checked, SourceError> {
        if self.asked > 0 && self.failed.len() == self.asked {
            return Err(self.failed.remove(0).1);
        }
        for (name, error) in self.failed {
            self.checked
                .warnings
                .push(format!("could not look up {name}: {}", error.reason()));
        }
        self.checked.data_from = Some(unix_now());
        Ok(self.checked)
    }
}

/// The SHA-256 GitHub gives for a release file (`sha256:<hex>`).
pub(crate) fn github_digest(asset: &Asset) -> Option<FileDigest> {
    let hex = asset.digest.as_deref()?.strip_prefix("sha256:")?;
    Some(FileDigest {
        algorithm: DigestAlgorithm::Sha256,
        hex: hex.to_ascii_lowercase(),
        from: "the GitHub release".to_string(),
    })
}

/// The SHA-256 of the release file `name` in a checksum file the release publishes beside it (`<name>.sha256`,
/// `SHA256SUMS`, `checksums.txt`…): a line with the file's name, or the file's only checksum.
pub(crate) fn published_checksum(host: &Host, assets: &[Asset], name: &str) -> Result<Option<FileDigest>, SourceError> {
    let own = [format!("{name}.sha256"), format!("{name}.sha256sum")];
    let shared = ["sha256sums", "sha256sums.txt", "checksums.txt", "checksums.sha256"];
    let Some(file) = assets
        .iter()
        .find(|asset| own.contains(&asset.name) || shared.contains(&asset.name.to_ascii_lowercase().as_str()))
    else {
        return Ok(None);
    };
    let Fetched::Found(text) = host.fetch(&file.url)? else {
        return Ok(None);
    };
    let is_hex = |word: &&str| word.len() == 64 && word.chars().all(|c| c.is_ascii_hexdigit());
    let lines: Vec<&str> = text.lines().filter(|line| !line.trim().is_empty()).collect();
    let line = lines
        .iter()
        .find(|line| line.split_whitespace().any(|word| word.trim_start_matches('*') == name))
        .or_else(|| lines.first().filter(|_| lines.len() == 1 && own.contains(&file.name)));
    Ok(line
        .and_then(|line| line.split_whitespace().find(is_hex))
        .map(|hex| FileDigest {
            algorithm: DigestAlgorithm::Sha256,
            hex: hex.to_ascii_lowercase(),
            from: format!("{} in the GitHub release", file.name),
        }))
}

/// `dir/name`, or `dir/name (2)`… when something is there or another download of the plan takes it.
pub(crate) fn free_path(host: &Host, dir: &Path, name: &str, taken: &[PathBuf]) -> PathBuf {
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name, String::new()),
    };
    (1..)
        .map(|n| match n {
            1 => dir.join(name),
            n => dir.join(format!("{stem} ({n}){extension}")),
        })
        .find(|path| host.symlink_metadata(path).is_none() && !taken.contains(path))
        .unwrap_or_else(|| dir.join(name))
}

/// A release's version: its tag without a leading `v`.
pub(crate) fn release_version(tag: &str) -> String {
    tag.strip_prefix(['v', 'V'])
        .filter(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        .unwrap_or(tag)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use housekeeper_core::testing::{FakeRunner, FakeWeb, Fixture};
    use housekeeper_core::{Scope, SourceId, WebResponse};

    #[test]
    fn registries_give_the_newest_stable_version() {
        let fixture = Fixture::new();
        // crates.io's index: one release per line, oldest first (as `https://index.crates.io/2/sd` answered).
        let index = "{\"name\":\"sd\",\"vers\":\"0.7.6\",\"yanked\":false}\n\
            {\"name\":\"sd\",\"vers\":\"1.0.0-beta.0\",\"yanked\":false}\n\
            {\"name\":\"sd\",\"vers\":\"1.0.0\",\"yanked\":false}\n\
            {\"name\":\"sd\",\"vers\":\"1.0.1\",\"yanked\":true}\n";
        let not_found = WebResponse {
            status: 404,
            ..WebResponse::default()
        };
        let web = FakeWeb::new()
            .respond("https://index.crates.io/2/sd", index)
            .respond("https://index.crates.io/ri/pg/ripgrep", "{\"vers\":\"14.1.1\"}\n")
            .respond("https://index.crates.io/3/b/bat", "{\"vers\":\"0.25.0\"}\n")
            .respond(
                "https://pypi.org/pypi/ruamel-yaml/json",
                "{\"info\": {\"version\": \"0.18.10\"}}",
            )
            .respond_with("https://pypi.org/pypi/no-such/json", not_found)
            .respond(
                "https://api.github.com/repos/oven-sh/bun/releases/latest",
                "{\"tag_name\": \"bun-v1.4.5\", \"name\": \"Bun v1.4.5\"}",
            )
            .respond(
                "https://static.rust-lang.org/rustup/release-stable.toml",
                "schema-version = '1'\nversion = '1.29.3'\n",
            );
        let host = fixture.host_with_web(FakeRunner::new(), web);
        assert_eq!(crates_io(&host, "sd").unwrap().as_deref(), Some("1.0.0"));
        assert_eq!(crates_io(&host, "ripgrep").unwrap().as_deref(), Some("14.1.1"));
        assert_eq!(crates_io(&host, "BAT").unwrap().as_deref(), Some("0.25.0"));
        assert_eq!(pypi(&host, "Ruamel.Yaml").unwrap().as_deref(), Some("0.18.10"));
        assert_eq!(pypi(&host, "no_such").unwrap(), None);
        assert_eq!(github(&host, "oven-sh/bun", "bun-v").unwrap().as_deref(), Some("1.4.5"));
        let rustup = "https://static.rust-lang.org/rustup/release-stable.toml";
        assert_eq!(toml_value(&host, rustup, "version").unwrap().as_deref(), Some("1.29.3"));
    }

    #[test]
    fn a_newer_version_is_an_update_and_one_failed_lookup_a_warning() {
        let package = |name: &str| Package::new(SourceId::new("uv"), name, name, Scope::User);
        let mut lookups = Lookups::default();
        lookups.found(&package("ruff"), "0.9.10", Ok(Some("0.10.0".into())));
        lookups.found(&package("black"), "26.10.1", Ok(Some("26.10.1".into())));
        lookups.found(&package("pre"), "2.0.0", Ok(Some("1.9.0".into())));
        lookups.found(
            &package("mypy"),
            "1.0",
            Err(SourceError::Web {
                url: "https://pypi.org/pypi/mypy/json".into(),
                reason: "timed out".into(),
            }),
        );
        let checked = lookups.finish().unwrap();
        assert_eq!(checked.updates.len(), 1);
        assert_eq!(checked.updates[0].installed.as_deref(), Some("0.9.10"));
        assert_eq!(checked.updates[0].version, "0.10.0");
        assert_eq!(checked.warnings.len(), 1, "{:?}", checked.warnings);
        assert!(checked.warnings[0].starts_with("could not look up mypy"));

        let mut all_failed = Lookups::default();
        all_failed.found(&package("mypy"), "1.0", Err(SourceError::parse("x", "y")));
        assert!(all_failed.finish().is_err());
    }
}

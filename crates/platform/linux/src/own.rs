//! Housekeeper's own updates (decision D76): the project's latest GitHub release, offered as an update of the installed
//! Housekeeper whichever source holds it (a package manager's package, or an AppImage kept by Housekeeper), and
//! fetched as the release's file for that source, checked against the checksum the release publishes, and installed
//! through the install review (D61).

use housekeeper_core::{Host, InstallAfter, OWN_ORIGIN, Package, ReleaseNotes, SourceError, Step, Update, UpdatePlan};

use crate::published::{
    Release, compare_versions, free_path, github_digest, github_release, published_checksum, release_version,
};
use crate::xdg::download_dir;

/// The repository that publishes Housekeeper.
const REPO: &str = "mhsiddiqui/housekeeper";

/// Whether `package` is Housekeeper: the package of that name of a source that installs files, or the AppImage.
pub(crate) fn is_housekeeper(package: &Package) -> bool {
    matches!(package.source.as_str(), "dpkg" | "rpm" | "pacman" | "appimage")
        && package.name.eq_ignore_ascii_case("housekeeper")
}

/// The name of the release's file for a package of `source` on a processor named `arch` (as Rust names it): the
/// `.deb` for Debian's tools, the `.rpm`, the Arch package, the AppImage.
fn file_for(source: &str, arch: &str, name: &str) -> bool {
    let deb_arch = match arch {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    };
    match source {
        "dpkg" => name.starts_with("housekeeper_") && name.ends_with(&format!("_{deb_arch}.deb")),
        "rpm" => name.starts_with("housekeeper-") && name.ends_with(&format!(".{arch}.rpm")),
        "pacman" => name.starts_with("housekeeper-") && name.ends_with(&format!("-{arch}.pkg.tar.zst")),
        "appimage" => name.starts_with("housekeeper-") && name.ends_with(&format!("-{arch}.AppImage")),
        _ => false,
    }
}

/// The latest release when it is newer than the installed `package`; `None` when it is not or there is none.
fn newer(host: &Host, package: &Package) -> Result<Option<Release>, SourceError> {
    let Some(release) = github_release(host, REPO, None)? else {
        return Ok(None);
    };
    let version = release_version(&release.tag);
    Ok(match package.version.as_deref() {
        Some(installed) if compare_versions(&version, installed).is_gt() => Some(release),
        Some(_) => None,
        None => Some(release),
    })
}

pub(crate) fn own_update(host: &Host, package: &Package) -> Result<Option<Update>, SourceError> {
    if !is_housekeeper(package) {
        return Ok(None);
    }
    let Some(release) = newer(host, package)? else {
        return Ok(None);
    };
    let mut update = Update::of(package, release_version(&release.tag));
    update.origin = Some(OWN_ORIGIN.to_string());
    Ok(Some(update))
}

pub(crate) fn plan_own_update(host: &Host, package: &Package, update: &Update) -> Result<UpdatePlan, SourceError> {
    let fail = |reason: String| SourceError::parse(package.name.as_str(), reason);
    let release = newer(host, package)?.ok_or_else(|| fail("no newer release is published any more".into()))?;
    let version = release_version(&release.tag);
    if version != update.version {
        return Err(fail(format!(
            "the newest release is {version} now, not {}; check for updates again",
            update.version
        )));
    }
    let source = package.source.as_str();
    let asset = release
        .assets
        .iter()
        .find(|asset| file_for(source, std::env::consts::ARCH, &asset.name))
        .ok_or_else(|| {
            fail(format!(
                "release {} has no file for {source} on {}",
                release.tag,
                std::env::consts::ARCH
            ))
        })?;
    let digest = match github_digest(asset) {
        Some(digest) => Some(digest),
        None => published_checksum(host, &release.assets, &asset.name)?,
    };
    let downloads = download_dir(host).unwrap_or_else(|| host.home().join("Downloads"));
    let to = free_path(host, &downloads, &asset.name, &[]);
    let mut plan = UpdatePlan::new(std::slice::from_ref(update), Vec::new());
    if digest.is_none() {
        plan.cautions.push(format!(
            "release {} publishes no checksum for {}, so only the HTTPS connection vouches for the download",
            release.tag, asset.name
        ));
    }
    plan.steps.push(Step::download(asset.url.clone(), &to, digest));
    plan.installs.push(InstallAfter {
        file: to,
        replacing: package.id.clone(),
    });
    plan.cautions.push(
        "the new Housekeeper is installed as `housekeeper install` installs a file, after its plan is shown; this \
         window keeps running the version it started as until Housekeeper is opened again"
            .to_string(),
    );
    Ok(plan)
}

pub(crate) fn own_notes(host: &Host, update: &Update) -> Result<Option<ReleaseNotes>, SourceError> {
    let Some(release) = github_release(host, REPO, Some(&format!("v{}", update.version)))? else {
        return Ok(None);
    };
    Ok(release
        .body
        .filter(|body| !body.trim().is_empty())
        .map(|text| ReleaseNotes {
            from: format!("Housekeeper {}'s release on GitHub", update.version),
            text,
        }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use housekeeper_core::testing::{FakeRunner, FakeWeb, Fixture, HOME};
    use housekeeper_core::{DigestAlgorithm, FileDigest, Scope, SourceId};

    const LATEST: &str = "https://api.github.com/repos/mhsiddiqui/housekeeper/releases/latest";
    const TAGGED: &str = "https://api.github.com/repos/mhsiddiqui/housekeeper/releases/tags/v0.8.0";

    fn installed(source: &'static str, name: &str, version: &str) -> Package {
        let mut package = Package::new(SourceId::new(source), name, name, Scope::System);
        package.version = Some(version.to_string());
        package
    }

    /// A release of 0.8.0 with the file for each way of installing it, for the processor the tests run on.
    fn release(digest: Option<&str>) -> String {
        let deb_arch = if std::env::consts::ARCH == "aarch64" {
            "arm64"
        } else {
            "amd64"
        };
        let arch = std::env::consts::ARCH;
        let file = |name: String| {
            let digest = digest.map_or(String::new(), |hex| format!(", \"digest\": \"sha256:{hex}\""));
            format!("{{\"name\": \"{name}\", \"browser_download_url\": \"https://example.org/{name}\"{digest}}}")
        };
        let files = [
            format!("housekeeper_0.8.0-1_{deb_arch}.deb"),
            format!("housekeeper-0.8.0-1.{arch}.rpm"),
            "housekeeper-0.8.0-x86_64-linux.tar.gz".to_string(),
        ];
        let files: Vec<String> = files.into_iter().map(file).collect();
        format!(
            "{{\"tag_name\": \"v0.8.0\", \"body\": \"## Fixed\\n- the icon\\u001b[31m\", \"assets\": [{}]}}",
            files.join(",")
        )
    }

    #[test]
    fn a_newer_release_is_an_update_of_the_installed_housekeeper_and_nothing_else_is_asked_about() {
        let fixture = Fixture::new();
        let web = FakeWeb::new().respond(LATEST, &release(None));
        let host = fixture.host_with_web(FakeRunner::new(), web);

        let update = own_update(&host, &installed("dpkg", "housekeeper", "0.7.1-1"))
            .unwrap()
            .unwrap();
        assert_eq!(
            (update.version.as_str(), update.installed.as_deref()),
            ("0.8.0", Some("0.7.1-1"))
        );
        assert_eq!(update.origin.as_deref(), Some(OWN_ORIGIN));

        for package in [
            installed("dpkg", "housekeeper", "0.8.0-1"),
            installed("dpkg", "housekeeper", "0.9.0-1"),
            installed("dpkg", "housekeeper-extras", "0.1"),
            installed("npm", "housekeeper", "0.1"),
        ] {
            assert_eq!(own_update(&host, &package).unwrap(), None, "{package:?}");
        }
    }

    #[test]
    fn the_plan_downloads_the_file_for_how_it_was_installed_checks_it_and_installs_it_in_place_of_the_package() {
        let fixture = Fixture::new();
        let web = FakeWeb::new()
            .respond(LATEST, &release(Some(&"ab".repeat(32))))
            .respond(TAGGED, &release(None));
        let host = fixture.host_with_web(FakeRunner::new(), web);

        let package = installed("rpm", "housekeeper", "0.7.1-1");
        let update = own_update(&host, &package).unwrap().unwrap();
        let plan = plan_own_update(&host, &package, &update).unwrap();

        let arch = std::env::consts::ARCH;
        let name = format!("housekeeper-0.8.0-1.{arch}.rpm");
        let to = format!("{HOME}/Downloads/{name}");
        let digest = FileDigest {
            algorithm: DigestAlgorithm::Sha256,
            hex: "ab".repeat(32),
            from: "the GitHub release".into(),
        };
        assert_eq!(
            plan.steps,
            [Step::download(format!("https://example.org/{name}"), &to, Some(digest))]
        );
        assert_eq!(
            plan.installs,
            [InstallAfter {
                file: to.into(),
                replacing: package.id.clone()
            }]
        );
        assert!(plan.blockers.is_empty());

        // Where the release has no file for the source, the plan is refused with the reason.
        let arch_package = installed("pacman", "housekeeper", "0.7.1-1");
        let update = own_update(&host, &arch_package).unwrap().unwrap();
        let refused = plan_own_update(&host, &arch_package, &update).unwrap_err().reason();
        assert!(refused.contains("no file for pacman"), "{refused}");
    }

    #[test]
    fn a_release_without_a_checksum_says_so_and_its_text_is_the_notes() {
        let fixture = Fixture::new();
        let web = FakeWeb::new()
            .respond(LATEST, &release(None))
            .respond(TAGGED, &release(None));
        let host = fixture.host_with_web(FakeRunner::new(), web);
        let package = installed("dpkg", "housekeeper", "0.7.1-1");
        let update = own_update(&host, &package).unwrap().unwrap();

        let plan = plan_own_update(&host, &package, &update).unwrap();
        assert!(
            plan.cautions
                .iter()
                .any(|caution| caution.contains("publishes no checksum"))
        );
        assert!(matches!(
            &plan.steps[0],
            housekeeper_core::Step {
                action: housekeeper_core::Action::Download { digest: None, .. },
                ..
            }
        ));

        let notes = own_notes(&host, &update).unwrap().unwrap();
        assert!(notes.text.starts_with("## Fixed"), "{}", notes.text);
    }
}

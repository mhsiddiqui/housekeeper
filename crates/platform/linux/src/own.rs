//! Housekeeper's own updates (decision D76): the project's latest GitHub release, offered as an update of the installed
//! Housekeeper whichever source holds it (a package manager's package, or an AppImage kept by Housekeeper), and
//! fetched as the release's file for that source, checked against the checksum the release publishes, and installed
//! through the install review (D61).

use housekeeper_core::{
    DigestAlgorithm, Fetched, FileDigest, Host, InstallAfter, OWN_ORIGIN, Package, ReleaseNotes, SourceError, Step,
    Update, UpdatePlan,
};
use minisign_verify::{PublicKey, Signature};

use crate::published::{Release, compare_versions, free_path, github_release, release_version};

/// The repository that publishes Housekeeper.
const REPO: &str = "mhsiddiqui/housekeeper";

/// The release files that carry the checksums, and the signature of them made with a release key.
const SUMS: &str = "SHA256SUMS";
const SIGNATURE: &str = "SHA256SUMS.minisig";

/// The minisign public keys Housekeeper's releases are signed with, in base64 (D77). More than one can be listed so a
/// key can be replaced without cutting off the updates of the versions that know the old one.
const RELEASE_KEYS: &[&str] = &["RWS/2Hyd6wU1yHBqnLwtdnvgdEQVrewRhCUMKpJMLEppozCHCzStMsz4"];

/// The sources that can hold Housekeeper: the package managers that install files, and AppImages.
pub(crate) const HOUSEKEEPER_SOURCES: &[&str] = &["dpkg", "rpm", "pacman", "appimage"];

/// Whether `package` is Housekeeper: the package of that name of a source that installs files, or the AppImage.
pub(crate) fn is_housekeeper(package: &Package) -> bool {
    HOUSEKEEPER_SOURCES.contains(&package.source.as_str()) && package.name.eq_ignore_ascii_case("housekeeper")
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
    plan_signed_update(host, package, update, std::env::consts::ARCH, RELEASE_KEYS)
}

/// [`plan_own_update`] for a processor named `arch` (as Rust names it), trusting releases signed with `keys`.
fn plan_signed_update(
    host: &Host,
    package: &Package,
    update: &Update,
    arch: &str,
    keys: &[&str],
) -> Result<UpdatePlan, SourceError> {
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
        .find(|asset| file_for(source, arch, &asset.name))
        .ok_or_else(|| fail(format!("release {} has no file for {source} on {arch}", release.tag)))?;
    let digest = signed_digest(host, &release, &asset.name, keys).map_err(fail)?;
    let to = free_path(host, &host.update_downloads(), &asset.name, &[]);
    let mut plan = UpdatePlan::new(std::slice::from_ref(update), Vec::new());
    plan.steps.push(Step::download(asset.url.clone(), &to, Some(digest)));
    plan.installs.push(InstallAfter {
        file: to,
        replacing: package.id.clone(),
    });
    plan.cautions.push(
        "the new Housekeeper is installed as `housekeeper install` installs a file, after its plan is shown, and the \
         file is removed once it is installed; a window that is open keeps running the version it started as until \
         it is closed and opened again (the desktop app does that by itself)"
            .to_string(),
    );
    Ok(plan)
}

/// The SHA-256 of the release file `name`, from the release's `SHA256SUMS` once its `SHA256SUMS.minisig` is a
/// signature by one of `keys` (decision D77): a checksum from the release itself would vouch for nothing if the
/// release were replaced. A release without both files, or whose signature is not by a trusted key, gives the reason.
fn signed_digest(host: &Host, release: &Release, name: &str, keys: &[&str]) -> Result<FileDigest, String> {
    let tag = &release.tag;
    let fetch = |file: &str| -> Result<String, String> {
        let asset = release.assets.iter().find(|asset| asset.name == file).ok_or_else(|| {
            format!("release {tag} has no {file}, so it is not signed and Housekeeper will not install it")
        })?;
        match host.fetch(&asset.url) {
            Ok(Fetched::Found(text)) => Ok(text),
            Ok(_) => Err(format!("release {tag}'s {file} could not be found")),
            Err(error) => Err(format!("release {tag}'s {file} could not be read: {}", error.reason())),
        }
    };
    let sums = fetch(SUMS)?;
    let signature = Signature::decode(&fetch(SIGNATURE)?)
        .map_err(|error| format!("release {tag}'s {SIGNATURE} is not a signature: {error}"))?;
    let trusted = keys
        .iter()
        .any(|key| PublicKey::from_base64(key).is_ok_and(|key| key.verify(sums.as_bytes(), &signature, false).is_ok()));
    if !trusted {
        return Err(format!(
            "release {tag}'s {SUMS} is not signed with Housekeeper's release key, so Housekeeper will not install it"
        ));
    }
    let is_hex = |word: &&str| word.len() == 64 && word.chars().all(|c| c.is_ascii_hexdigit());
    sums.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let hex = words.next().filter(is_hex)?;
            (words.next()?.trim_start_matches('*') == name).then(|| hex.to_ascii_lowercase())
        })
        .next()
        .map(|hex| FileDigest {
            algorithm: DigestAlgorithm::Sha256,
            hex,
            from: format!("{SUMS}, signed with Housekeeper's release key"),
        })
        .ok_or_else(|| format!("the signed {SUMS} of release {tag} lists no checksum for {name}"))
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
    use housekeeper_core::{Action, Scope, SourceId};

    const LATEST: &str = "https://api.github.com/repos/mhsiddiqui/housekeeper/releases/latest";
    const SUMS_URL: &str = "https://example.org/SHA256SUMS";
    const SIGNATURE_URL: &str = "https://example.org/SHA256SUMS.minisig";

    // A key made for these tests with `rsign generate`, and a signature of SUMS_TEXT made with it; and another key.
    const TEST_KEY: &str = "RWTMqHD26AaRMEqgREYafUvR8qrdVJ8/cykqNZbwKFZHamkt6ffMO3JA";
    const OTHER_KEY: &str = "RWQ1+s/XNCMB3Oshn3XQiy/5s8f22VpOOG1t7JMxWDPF681m25uXYP5k";
    const SUMS_TEXT: &str = "\
abababababababababababababababababababababababababababababababab  housekeeper-0.8.0-1.x86_64.rpm
cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd  housekeeper_0.8.0-1_amd64.deb
";
    const SIGNATURE_TEXT: &str = "untrusted comment: signature from rsign secret key
RUTMqHD26AaRMF6zfPgbfk0pJn7c2d7VBNwlPwidKdY5sxOuC+Wc2jJHSa5+BbIDR3sp2HGWi7VRi4cNX1bacMJHj1Jk5boUUgM=
trusted comment: housekeeper 0.8.0
Yvxc4iON+/qaXN/k4avPolfed1owFVfkfrW+QevytBW90cZL3tG0sC5VB0lq/jtNblDO0JAlf4lWFBTWS5HhBQ==
";

    // Signed checksums that list the `.deb` only.
    const ONLY_DEB: &str =
        "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd  housekeeper_0.8.0-1_amd64.deb\n";
    const ONLY_DEB_SIGNATURE: &str = "untrusted comment: signature from rsign secret key
RUTMqHD26AaRMAcG39hmm4faNCNC0qYtcYHBCW9XXMyhI3zHyFssdlf3kVdaXLCCW8/9yimEycMHbv14jrvRraCmmjHx8zq6TQY=
trusted comment: housekeeper 0.8.0
pfSTDoYcvo5GmnOQcovZ2lDVx9gfwMFAlZ3AMD30I3d4Ezj8AvYfMVqWMCR7zpot9BQTs6gt23/U6tkWGkb5AA==
";

    fn installed(source: &'static str, name: &str, version: &str) -> Package {
        let mut package = Package::new(SourceId::new(source), name, name, Scope::System);
        package.version = Some(version.to_string());
        package
    }

    /// A release of 0.8.0 with a file for each of two ways of installing it, and the signed checksums when `signed`.
    fn release(signed: bool) -> String {
        let file =
            |name: &str| format!("{{\"name\": \"{name}\", \"browser_download_url\": \"https://example.org/{name}\"}}");
        let mut files = vec![
            file("housekeeper_0.8.0-1_amd64.deb"),
            file("housekeeper-0.8.0-1.x86_64.rpm"),
            file("housekeeper-0.8.0-x86_64-linux.tar.gz"),
            file("SHA256SUMS"),
        ];
        if signed {
            files.push(file("SHA256SUMS.minisig"));
        }
        format!(
            "{{\"tag_name\": \"v0.8.0\", \"body\": \"## Fixed\\n- the icon\\u001b[31m\", \"assets\": [{}]}}",
            files.join(",")
        )
    }

    fn web(signed: bool) -> FakeWeb {
        FakeWeb::new()
            .respond(LATEST, &release(signed))
            .respond(SUMS_URL, SUMS_TEXT)
            .respond(SIGNATURE_URL, SIGNATURE_TEXT)
            .respond("https://example.org/SHA256SUMS", SUMS_TEXT)
    }

    /// The plan for an installed package of `source` at 0.7.1, trusting `keys`.
    fn planned(web: FakeWeb, source: &'static str, keys: &[&str]) -> Result<UpdatePlan, String> {
        let fixture = Fixture::new();
        let host = fixture.host_with_web(FakeRunner::new(), web);
        let package = installed(source, "housekeeper", "0.7.1-1");
        let update = own_update(&host, &package).unwrap().unwrap();
        plan_signed_update(&host, &package, &update, "x86_64", keys).map_err(|error| error.reason())
    }

    #[test]
    fn a_newer_release_is_an_update_of_the_installed_housekeeper_and_nothing_else_is_asked_about() {
        let fixture = Fixture::new();
        let host = fixture.host_with_web(FakeRunner::new(), web(true));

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
    fn the_plan_downloads_the_file_for_how_it_was_installed_checked_against_the_signed_checksums() {
        let plan = planned(web(true), "rpm", &[TEST_KEY]).unwrap();

        let to = format!("{HOME}/.cache/housekeeper/downloads/housekeeper-0.8.0-1.x86_64.rpm");
        let digest = FileDigest {
            algorithm: DigestAlgorithm::Sha256,
            hex: "ab".repeat(32),
            from: "SHA256SUMS, signed with Housekeeper's release key".into(),
        };
        assert_eq!(
            plan.steps,
            [Step::download(
                "https://example.org/housekeeper-0.8.0-1.x86_64.rpm",
                &to,
                Some(digest)
            )]
        );
        assert_eq!(
            plan.installs,
            [InstallAfter {
                file: to.into(),
                replacing: "housekeeper".into()
            }]
        );
        assert!(plan.blockers.is_empty());

        let deb = planned(web(true), "dpkg", &[TEST_KEY]).unwrap();
        let Action::Download {
            digest: Some(digest), ..
        } = &deb.steps[0].action
        else {
            panic!("{:?}", deb.steps)
        };
        assert_eq!(digest.hex, "cd".repeat(32));
    }

    #[test]
    fn a_release_that_is_not_signed_by_a_trusted_key_is_not_installed() {
        // Another key's signature, and a key that is not a key.
        for keys in [&[OTHER_KEY][..], &["not a key"][..], &[][..]] {
            let reason = planned(web(true), "rpm", keys).unwrap_err();
            assert!(reason.contains("not signed with Housekeeper's release key"), "{reason}");
        }
        // No signature file in the release.
        let reason = planned(web(false), "rpm", &[TEST_KEY]).unwrap_err();
        assert!(reason.contains("has no SHA256SUMS.minisig"), "{reason}");
        // Checksums changed after they were signed: a different file's digest put in.
        let tampered = SUMS_TEXT.replace("abab", "ffff");
        let reason = planned(web(true).respond(SUMS_URL, &tampered), "rpm", &[TEST_KEY]).unwrap_err();
        assert!(reason.contains("not signed with Housekeeper's release key"), "{reason}");
        // Signed, but the file the plan needs is not in the signed checksums.
        let only_deb = web(true)
            .respond(SUMS_URL, ONLY_DEB)
            .respond(SIGNATURE_URL, ONLY_DEB_SIGNATURE);
        let reason = planned(only_deb, "rpm", &[TEST_KEY]).unwrap_err();
        assert!(
            reason.contains("lists no checksum for housekeeper-0.8.0-1.x86_64.rpm"),
            "{reason}"
        );
        // The release has no file for the source at all.
        let reason = planned(web(true), "pacman", &[TEST_KEY]).unwrap_err();
        assert!(reason.contains("no file for pacman on x86_64"), "{reason}");
    }

    #[test]
    fn the_keys_built_in_are_keys_and_the_first_is_the_one_the_release_workflow_checks_its_signature_against() {
        for key in RELEASE_KEYS {
            assert!(
                PublicKey::from_base64(key).is_ok(),
                "{key} is not a minisign public key"
            );
        }
        let file = include_str!("../../../../packaging/release/housekeeper-release.pub");
        assert_eq!(file.lines().last().map(str::trim), Some(RELEASE_KEYS[0]));
    }

    #[test]
    fn the_releases_text_is_the_notes() {
        let fixture = Fixture::new();
        let web = web(true).respond(
            "https://api.github.com/repos/mhsiddiqui/housekeeper/releases/tags/v0.8.0",
            &release(true),
        );
        let host = fixture.host_with_web(FakeRunner::new(), web);
        let package = installed("dpkg", "housekeeper", "0.7.1-1");
        let update = own_update(&host, &package).unwrap().unwrap();
        let notes = own_notes(&host, &update).unwrap().unwrap();
        assert!(notes.text.starts_with("## Fixed"), "{}", notes.text);
    }
}

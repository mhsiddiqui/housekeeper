//! Python packages installed with `pip install --user`, read from their `.dist-info` directories (PEP 376, PEP 566).

use std::path::{Component, Path, PathBuf};

use housekeeper_core::SourceCache;
use housekeeper_core::{
    Actor, Availability, FileList, FileType, Host, InstallReason, Package, PackageKind, RemovalPlan, Remover,
    ScanContext, Scope, Source, SourceError, SourceId, SourceInfo, SourceKind, Step, Tier,
};

use crate::provider::{Context, LinuxSource, register};
use crate::python::{site_packages, split_dist_info};

pub const ID: SourceId = SourceId::new("pip");

pub struct PipUserSource;

impl LinuxSource for PipUserSource {
    fn create(_: &Context<'_>) -> Self {
        Self
    }
}
register!(PipUserSource);

impl Source for PipUserSource {
    /// `~/.cache/pip`, or where `PIP_CACHE_DIR` puts pip's cache: the wheels and pages it downloaded.
    fn caches(&self, host: &Host) -> Vec<SourceCache> {
        let cache = host
            .var("PIP_CACHE_DIR")
            .filter(|dir| dir.starts_with('/'))
            .map_or_else(|| host.cache_home().join("pip"), PathBuf::from);
        vec![SourceCache {
            id: "pip".into(),
            label: "pip's download cache".into(),
            folders: vec![cache],
        }]
    }

    fn info(&self) -> SourceInfo {
        SourceInfo::new("pip", "pip (user)", SourceKind::Language)
            .evidence("its `.dist-info` folder in the user site-packages")
    }

    fn probe(&self, host: &Host) -> Availability {
        match site_packages(host, &user_base(host)) {
            Ok(dirs) if !dirs.is_empty() => Availability::Available { version: None },
            _ => Availability::unavailable("no user site-packages directory found"),
        }
    }

    fn inventory(&self, host: &Host, _: &ScanContext<'_>) -> Result<Vec<Package>, SourceError> {
        let mut packages = Vec::new();
        for (python, dir) in site_packages(host, &user_base(host))? {
            for entry in host.read_dir(&dir)? {
                if entry.file_type != Some(FileType::Dir) {
                    continue;
                }
                if let Some((name, version)) = split_dist_info(&entry.name) {
                    packages.push(read_dist_info(host, &python, &entry.path, name, version)?);
                }
            }
        }
        Ok(packages)
    }

    fn file_list(&self) -> Option<&dyn FileList> {
        Some(self)
    }

    fn remover(&self) -> Option<&dyn Remover> {
        Some(self)
    }
}

/// The paths in the package's `RECORD` (PEP 376), or the `.dist-info` directory alone when it has none.
impl FileList for PipUserSource {
    fn files(&self, host: &Host, package: &Package) -> Result<Vec<PathBuf>, SourceError> {
        let Some(dist_info) = &package.location else {
            return Ok(Vec::new());
        };
        let Some(record) = host.read_optional(dist_info.join("RECORD"))? else {
            return Ok(vec![dist_info.clone()]);
        };
        let site = dist_info.parent().unwrap_or(dist_info);
        Ok(record
            .lines()
            .filter_map(record_path)
            .map(|path| resolve(site, &path))
            .collect())
    }
}

/// `pip uninstall` run by the Python whose user site holds the package (the `pythonX.Y` its id starts with).
impl Remover for PipUserSource {
    fn plan(&self, host: &Host, package: &Package) -> Result<RemovalPlan, SourceError> {
        let Some((python, _)) = package.id.split_once('/') else {
            return Ok(RemovalPlan::unknown());
        };
        let (program, stdlib) = interpreter(host, python);
        let mut argv = vec![
            program,
            "-m".to_string(),
            "pip".to_string(),
            "uninstall".to_string(),
            "--yes".to_string(),
        ];
        // PEP 668: pip refuses to change anything, the user site included, for an interpreter whose standard
        // library holds `EXTERNALLY-MANAGED`. Removing a package from the user's own site does not touch what the
        // distribution installed, so overriding the refusal here is safe.
        if stdlib.is_some_and(|dir| host.exists(dir.join("EXTERNALLY-MANAGED"))) {
            argv.push("--break-system-packages".to_string());
        }
        argv.push(package.name.clone());
        Ok(RemovalPlan::new(
            Tier::PackageManager,
            vec![Step::run(Actor::User, argv)],
        ))
    }
}

/// The interpreter for `python` (`python3.12`) and its standard library: from the first of `/usr/local` and `/usr`
/// that has it, the order of the standard `PATH`, else the bare name with no known standard library.
fn interpreter(host: &Host, python: &str) -> (String, Option<PathBuf>) {
    for prefix in ["/usr/local", "/usr"] {
        let prefix = Path::new(prefix);
        let program = prefix.join("bin").join(python);
        if host.exists(&program) {
            return (program.display().to_string(), Some(prefix.join("lib").join(python)));
        }
    }
    (python.to_string(), None)
}

/// The path field of a `RECORD` line: CSV, with a path containing a comma double-quoted and `""` for a quote.
fn record_path(line: &str) -> Option<String> {
    let Some(quoted) = line.strip_prefix('"') else {
        return line
            .split(',')
            .next()
            .filter(|path| !path.is_empty())
            .map(str::to_string);
    };
    let mut path = String::new();
    let mut chars = quoted.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '"' {
            path.push(c);
        } else if chars.peek() == Some(&'"') {
            chars.next();
            path.push('"');
        } else {
            return Some(path).filter(|path| !path.is_empty());
        }
    }
    None
}

/// `relative` joined onto `base` with `.` and `..` resolved logically, without touching the file system.
fn resolve(base: &Path, relative: &str) -> PathBuf {
    let mut path = PathBuf::new();
    for component in base.join(relative).components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                path.pop();
            }
            other => path.push(other),
        }
    }
    path
}

/// `$PYTHONUSERBASE`, defaulting to `~/.local`.
fn user_base(host: &Host) -> PathBuf {
    host.dir_from_var("PYTHONUSERBASE", ".local")
}

fn read_dist_info(
    host: &Host,
    python: &str,
    dir: &Path,
    dir_name: &str,
    dir_version: &str,
) -> Result<Package, SourceError> {
    let metadata = host.read_optional(dir.join("METADATA"))?.unwrap_or_default();
    let headers = headers(&metadata);
    let header = |key: &str| {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| *v)
            .filter(|v| !v.is_empty() && *v != "UNKNOWN")
    };
    let name = header("Name").unwrap_or(dir_name);
    let mut package = Package::new(ID, format!("{python}/{name}"), name, Scope::User);
    package.version = Some(header("Version").unwrap_or(dir_version).to_string());
    package.summary = header("Summary").map(str::to_string);
    package.commands = host
        .read_optional(dir.join("entry_points.txt"))?
        .map(|text| scripts(&text))
        .unwrap_or_default();
    package.kind = if package.commands.is_empty() {
        PackageKind::Library
    } else {
        PackageKind::App
    };
    // PEP 376: installers write REQUESTED only for what the user asked for.
    package.reason = if host.exists(dir.join("REQUESTED")) {
        InstallReason::Explicit
    } else {
        InstallReason::Dependency
    };
    let python_label = python.replacen("python", "Python ", 1);
    let installer = host
        .read_optional(dir.join("INSTALLER"))?
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty());
    package.origin = Some(match installer {
        Some(installer) => format!("{installer}, {python_label}"),
        None => python_label,
    });
    package.location = Some(dir.to_path_buf());
    Ok(package)
}

/// Header fields of a core-metadata file; the body after the first blank line is the description.
fn headers(metadata: &str) -> Vec<(&str, &str)> {
    metadata
        .lines()
        .take_while(|line| !line.trim().is_empty())
        .filter_map(|line| line.split_once(':'))
        .map(|(key, value)| (key.trim(), value.trim()))
        .collect()
}

/// Script names from the `console_scripts` and `gui_scripts` sections of `entry_points.txt`.
fn scripts(entry_points: &str) -> Vec<String> {
    let mut in_scripts = false;
    let mut names = Vec::new();
    for line in entry_points.lines().map(str::trim) {
        if line.starts_with('[') {
            in_scripts = matches!(line, "[console_scripts]" | "[gui_scripts]");
            continue;
        }
        if !in_scripts || line.starts_with(['#', ';']) {
            continue;
        }
        if let Some((name, _)) = line.split_once('=') {
            names.push(name.trim().to_string());
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use housekeeper_core::testing::{FakeRunner, Fixture};

    const SITE_311: &str = "/home/user/.local/lib/python3.11/site-packages";
    const SITE_312: &str = "/home/user/.local/lib/python3.12/site-packages";

    const COVERAGE_METADATA: &str = "\
Metadata-Version: 2.4
Name: coverage
Version: 7.14.0
Summary: Code coverage measurement for Python
Home-page: https://github.com/coveragepy/coveragepy
Classifier: Development Status :: 5 - Production/Stable
Requires-Python: >=3.10
Description-Content-Type: text/x-rst

Summary: not a header, part of the description
";

    const COVERAGE_ENTRY_POINTS: &str = "\
[console_scripts]
coverage = coverage.cmdline:main
coverage-3.11 = coverage.cmdline:main_deprecated

[pytest11]
cov = pytest_cov.plugin
";

    fn fixture() -> Fixture {
        let fixture = Fixture::new();
        let coverage = format!("{SITE_311}/coverage-7.14.0.dist-info");
        let markupsafe = format!("{SITE_311}/markupsafe-3.0.3.dist-info");
        let mako = format!("{SITE_312}/Mako-1.3.10.dist-info");
        fixture
            .file(&format!("{coverage}/METADATA"), COVERAGE_METADATA)
            .file(&format!("{coverage}/entry_points.txt"), COVERAGE_ENTRY_POINTS)
            .file(&format!("{coverage}/INSTALLER"), "pip\n")
            .file(&format!("{coverage}/REQUESTED"), "")
            .file(
                &format!("{markupsafe}/METADATA"),
                "Metadata-Version: 2.1\nName: MarkupSafe\nVersion: 3.0.3\nSummary: Safely add untrusted strings to HTML/XML markup.\n",
            )
            .file(&format!("{markupsafe}/INSTALLER"), "uv")
            .dir(&format!("{SITE_311}/coverage"))
            .file(&format!("{SITE_311}/a1_coverage.pth"), "")
            .file(
                &format!("{mako}/METADATA"),
                "Metadata-Version: 2.1\nName: Mako\nVersion: 1.3.10\nSummary: UNKNOWN\n",
            )
            .file(&format!("{mako}/REQUESTED"), "")
            .file(&format!("{mako}/entry_points.txt"), "[console_scripts]\nmako-render = mako.cmd:cmdline\n");
        fixture
    }

    fn find<'a>(packages: &'a [Package], id: &str) -> &'a Package {
        packages.iter().find(|p| p.id == id).unwrap()
    }

    #[test]
    fn lists_dist_info_per_python_version() {
        let packages = PipUserSource
            .inventory(&fixture().host(FakeRunner::new()), &ScanContext::default())
            .unwrap();
        let ids: Vec<_> = packages.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["python3.11/coverage", "python3.11/MarkupSafe", "python3.12/Mako"]);
        let coverage = find(&packages, "python3.11/coverage");
        assert_eq!(coverage.version.as_deref(), Some("7.14.0"));
        assert_eq!(
            coverage.summary.as_deref(),
            Some("Code coverage measurement for Python")
        );
        assert_eq!(coverage.origin.as_deref(), Some("pip, Python 3.11"));
        assert_eq!(coverage.scope, Scope::User);
        assert_eq!(
            coverage.location.as_deref(),
            Some(Path::new(SITE_311).join("coverage-7.14.0.dist-info").as_path())
        );
        assert_eq!(
            find(&packages, "python3.11/MarkupSafe").origin.as_deref(),
            Some("uv, Python 3.11")
        );
        assert_eq!(find(&packages, "python3.12/Mako").summary, None);
    }

    #[test]
    fn requested_marker_decides_the_reason() {
        let packages = PipUserSource
            .inventory(&fixture().host(FakeRunner::new()), &ScanContext::default())
            .unwrap();
        assert_eq!(find(&packages, "python3.11/coverage").reason, InstallReason::Explicit);
        assert_eq!(
            find(&packages, "python3.11/MarkupSafe").reason,
            InstallReason::Dependency
        );
    }

    #[test]
    fn console_scripts_are_commands() {
        let packages = PipUserSource
            .inventory(&fixture().host(FakeRunner::new()), &ScanContext::default())
            .unwrap();
        let coverage = find(&packages, "python3.11/coverage");
        assert_eq!(coverage.commands, ["coverage", "coverage-3.11"]);
        assert_eq!(coverage.kind, PackageKind::App);
        let markupsafe = find(&packages, "python3.11/MarkupSafe");
        assert!(markupsafe.commands.is_empty());
        assert_eq!(markupsafe.kind, PackageKind::Library);
    }

    #[test]
    fn falls_back_to_the_directory_name_without_metadata() {
        let fixture = Fixture::new();
        fixture.dir("/srv/pybase/lib/python3.13/site-packages/requests-2.32.5.dist-info");
        let host = fixture.host_with_vars(FakeRunner::new(), &[("PYTHONUSERBASE", "/srv/pybase")]);
        let packages = PipUserSource.inventory(&host, &ScanContext::default()).unwrap();
        assert_eq!(packages.len(), 1);
        assert_eq!(packages[0].id, "python3.13/requests");
        assert_eq!(packages[0].version.as_deref(), Some("2.32.5"));
        assert_eq!(packages[0].origin.as_deref(), Some("Python 3.13"));
        assert_eq!(packages[0].reason, InstallReason::Dependency);
    }

    #[test]
    fn probe_needs_a_user_site_packages() {
        let fixture = Fixture::new();
        fixture.dir("/home/user/.local/lib/python2.7/site-packages");
        assert!(matches!(
            PipUserSource.probe(&fixture.host(FakeRunner::new())),
            Availability::Unavailable { .. }
        ));
        fixture.dir(SITE_312);
        assert_eq!(
            PipUserSource.probe(&fixture.host(FakeRunner::new())),
            Availability::Available { version: None }
        );
    }

    #[test]
    fn files_come_from_record_relative_to_site_packages() {
        let fixture = fixture();
        fixture.file(
            &format!("{SITE_312}/Mako-1.3.10.dist-info/RECORD"),
            "\
mako/__init__.py,sha256=abc,242
\"mako/odd,name.py\",sha256=def,12
\"mako/say \"\"hi\"\".txt\",,
../../../bin/mako-render,sha256=ghi,220
./mako/../Mako-1.3.10.dist-info/RECORD,,
",
        );
        let host = fixture.host(FakeRunner::new());
        let packages = PipUserSource.inventory(&host, &ScanContext::default()).unwrap();
        let files = PipUserSource.files(&host, find(&packages, "python3.12/Mako")).unwrap();
        let expected: Vec<PathBuf> = ["mako/__init__.py", "mako/odd,name.py", "mako/say \"hi\".txt"]
            .iter()
            .map(|path| Path::new(SITE_312).join(path))
            .chain([
                PathBuf::from("/home/user/.local/bin/mako-render"),
                Path::new(SITE_312).join("Mako-1.3.10.dist-info/RECORD"),
            ])
            .collect();
        assert_eq!(files, expected);
    }

    #[test]
    fn files_without_record_are_the_dist_info_directory() {
        let fixture = fixture();
        let host = fixture.host(FakeRunner::new());
        let packages = PipUserSource.inventory(&host, &ScanContext::default()).unwrap();
        let files = PipUserSource
            .files(&host, find(&packages, "python3.11/coverage"))
            .unwrap();
        assert_eq!(files, [Path::new(SITE_311).join("coverage-7.14.0.dist-info")]);
    }

    #[test]
    fn removal_breaks_system_packages_only_when_python_is_externally_managed() {
        let fixture = fixture();
        fixture
            .executable("/usr/bin/python3.12", "")
            .file("/usr/lib/python3.12/EXTERNALLY-MANAGED", "[externally-managed]\n")
            .executable("/usr/local/bin/python3.11", "")
            .file("/usr/lib/python3.11/EXTERNALLY-MANAGED", "[externally-managed]\n");
        let host = fixture.host(FakeRunner::new());
        let packages = PipUserSource.inventory(&host, &ScanContext::default()).unwrap();

        let mako = PipUserSource.plan(&host, find(&packages, "python3.12/Mako")).unwrap();
        assert_eq!(mako.tier, Tier::PackageManager);
        assert_eq!(
            mako.steps,
            [Step::run(
                Actor::User,
                [
                    "/usr/bin/python3.12",
                    "-m",
                    "pip",
                    "uninstall",
                    "--yes",
                    "--break-system-packages",
                    "Mako"
                ]
            )]
        );

        let coverage = PipUserSource
            .plan(&host, find(&packages, "python3.11/coverage"))
            .unwrap();
        assert_eq!(
            coverage.steps,
            [Step::run(
                Actor::User,
                [
                    "/usr/local/bin/python3.11",
                    "-m",
                    "pip",
                    "uninstall",
                    "--yes",
                    "coverage"
                ]
            )]
        );
        assert!(PipUserSource.remover().is_some());
    }
}

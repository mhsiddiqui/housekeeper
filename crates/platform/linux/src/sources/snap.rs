//! Snaps, read from snapd's REST API on its unix socket (the same API `snap` and App Center use).

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use housekeeper_core::history::unix_now;
use housekeeper_core::{
    Availability, CHECK_TIMEOUT, Checked, Cmd, Dependants, FileInstaller, FilePackage, HoldPlan, Holds, Host,
    InstallFile, InstallPlan, InstallReason, Package, PackageHold, PackageInstall, PackageKind, PackageRemoval,
    PackageUpgrade, RemovalPlan, Remover, ScanContext, Scope, Source, SourceError, SourceId, SourceInfo, SourceKind,
    Step, Update, UpdatePlan, Updater, UpgradeTo,
};
use serde::Deserialize;

use crate::formats::{field, machine, path_arg};
use crate::provider::{Context, FileFormat, LinuxSource, register};
use crate::tools::{command_for, removal};

pub const ID: SourceId = SourceId::new("snap");

const SOCKET: &str = "/run/snapd.socket";
const TIMEOUT: Duration = Duration::from_secs(30);

pub struct SnapSource;

impl LinuxSource for SnapSource {
    const FILES: &'static [FileFormat] = &[FileFormat {
        id: "snap",
        title: "Snap package",
        suffixes: &[".snap"],
        matches: is_squashfs,
        evidence: "a SquashFS image (`hsqs`) named `.snap`",
        read: read_snap_file,
    }];

    fn create(_: &Context<'_>) -> Self {
        Self
    }
}
register!(SnapSource);

/// A `.snap` is a SquashFS image (little-endian magic `hsqs`).
fn is_squashfs(head: &[u8]) -> bool {
    head.starts_with(b"hsqs")
}

/// What a `.snap` holds, from its `meta/snap.yaml` through `unsquashfs` (squashfs-tools, which snapd needs); nothing
/// on systems without it.
fn read_snap_file(host: &Host, path: &Path, _: &[u8]) -> Result<Option<FilePackage>, SourceError> {
    if !host.has_program("unsquashfs") {
        return Ok(None);
    }
    let yaml = host.run_ok(
        &Cmd::new("unsquashfs")
            .arg("-cat")
            .arg(path_arg(host, path))
            .arg("meta/snap.yaml"),
    )?;
    let value = |key: &str| field(&yaml, key, ':').map(str::to_string);
    Ok(Some(FilePackage {
        name: value("name"),
        version: value("version"),
        title: value("title"),
        arch: only_architecture(&yaml).and_then(machine),
        ..FilePackage::default()
    }))
}

/// The one processor `snap.yaml`'s `architectures` names (`[amd64]` or a `- amd64` list); `None` for several, none
/// (snapd then takes the snap for the processor it was built on, which the file does not say) or `all`.
fn only_architecture(yaml: &str) -> Option<&str> {
    let mut lines = yaml.lines();
    let inline = lines.find_map(|line| line.strip_prefix("architectures:"))?.trim();
    let names: Vec<&str> = if inline.is_empty() {
        lines
            .map_while(|line| line.trim_start().strip_prefix('-'))
            .map(str::trim)
            .collect()
    } else {
        inline.trim_matches(['[', ']']).split(',').map(str::trim).collect()
    };
    match names.as_slice() {
        [name] => Some(name.trim_matches(['\'', '"'])),
        _ => None,
    }
}

impl Source for SnapSource {
    /// The ID of snapd's latest change (install, refresh, removal…), from its API.
    fn fingerprint(&self, host: &Host) -> Option<String> {
        if !host.exists(SOCKET) {
            return None;
        }
        let changes: Vec<Change> = get(&host.real_path(SOCKET), "/v2/changes?select=all").ok()?;
        changes
            .iter()
            .filter_map(|change| change.id.parse::<u64>().ok())
            .max()
            .map(|id| id.to_string())
    }

    fn info(&self) -> SourceInfo {
        SourceInfo::new("snap", "Snap", SourceKind::Universal).evidence("snapd's API (`/v2/snaps`)")
    }

    fn probe(&self, host: &Host) -> Availability {
        if !host.exists(SOCKET) {
            return Availability::unavailable("snapd is not running");
        }
        let version = get::<SystemInfo>(&host.real_path(SOCKET), "/v2/system-info")
            .ok()
            .map(|info| info.version);
        Availability::Available { version }
    }

    fn install_roots(&self, _host: &Host) -> Vec<PathBuf> {
        vec![PathBuf::from("/snap")]
    }

    fn inventory(&self, host: &Host, _: &ScanContext<'_>) -> Result<Vec<Package>, SourceError> {
        let snaps: Vec<Snap> = get(&host.real_path(SOCKET), "/v2/snaps")?;
        Ok(snaps.into_iter().map(Snap::into_package).collect())
    }

    fn dependant_lookup(&self) -> Option<&dyn Dependants> {
        Some(self)
    }

    fn remover(&self) -> Option<&dyn Remover> {
        Some(self)
    }

    fn file_installer(&self) -> Option<&dyn FileInstaller> {
        Some(self)
    }

    fn package_removal(&self) -> Option<&dyn PackageRemoval> {
        Some(self)
    }

    fn package_install(&self) -> Option<&dyn PackageInstall> {
        Some(self)
    }

    fn package_upgrade(&self) -> Option<&dyn PackageUpgrade> {
        Some(self)
    }

    fn package_hold(&self) -> Option<&dyn PackageHold> {
        Some(self)
    }

    fn updater(&self) -> Option<&dyn Updater> {
        Some(self)
    }
}

/// snapd asks the store which installed snaps have a newer revision in the channel each one tracks
/// (`/v2/find?select=refresh`), the question `snap refresh --list` asks; it needs no root (D57).
impl Updater for SnapSource {
    fn check(&self, host: &Host, installed: &[Package]) -> Result<Checked, SourceError> {
        let found: Vec<Candidate> = get_within(&host.real_path(SOCKET), "/v2/find?select=refresh", CHECK_TIMEOUT)?;
        let updates = found
            .into_iter()
            .filter_map(|candidate| {
                let package = installed.iter().find(|package| package.id == candidate.name)?;
                // A new revision may keep the version string (bases, snaps versioned by git commit).
                let version = if package.version.as_deref() == Some(candidate.version.as_str()) {
                    format!("{} (revision {})", candidate.version, candidate.revision)
                } else {
                    candidate.version
                };
                Some(Update::of(package, version).origin(candidate.channel.unwrap_or_default()))
            })
            .collect();
        Ok(Checked {
            updates,
            data_from: Some(unix_now()),
            warnings: Vec::new(),
        })
    }

    /// `snap refresh` of the chosen snaps by the root helper, since `snap` lets snapd ask for authorisation only on a
    /// terminal (D54, D58). snapd refreshes each to the newest revision of the channel it tracks; the version is the
    /// store's, without the revision the check adds when the version string stays the same.
    fn plan(&self, _: &Host, _: &[Package], updates: &[Update]) -> Result<UpdatePlan, SourceError> {
        let packages: Vec<UpgradeTo> = updates
            .iter()
            .map(|update| UpgradeTo {
                package: update.name.clone(),
                version: update
                    .version
                    .split_once(" (")
                    .map_or(update.version.as_str(), |(version, _)| version)
                    .to_string(),
            })
            .collect();
        let argv = refresh_command(&packages);
        Ok(UpdatePlan::new(
            updates,
            vec![Step::upgrade_packages("snap", packages, argv)],
        ))
    }

    fn in_update_all(&self) -> bool {
        true
    }

    fn holds(&self) -> Option<&dyn Holds> {
        Some(self)
    }
}

/// Refreshes held with `snap refresh --hold`, which snapd reports as `hold` (when the hold ends) in `/v2/snaps` (D60).
/// Holding and releasing go through the root helper, like every snap change (D54).
impl Holds for SnapSource {
    fn held(&self, host: &Host, installed: &[Package]) -> Result<Vec<(String, String)>, SourceError> {
        let snaps: Vec<Snap> = get(&host.real_path(SOCKET), "/v2/snaps")?;
        Ok(snaps
            .into_iter()
            .filter(|snap| installed.iter().any(|package| package.id == snap.name))
            .filter_map(|snap| Some((snap.name, held_until(&snap.hold?))))
            .collect())
    }

    fn plan(&self, _: &Host, package: &Package, hold: bool) -> Result<HoldPlan, SourceError> {
        let argv = hold_command(&package.id, hold);
        Ok(HoldPlan::new(vec![Step::hold_package("snap", &package.id, hold, argv)]))
    }
}

/// `snap refresh --hold` or `--unhold`, through the root helper.
impl PackageHold for SnapSource {
    fn hold_command(&self, _: &Host, package: &str, hold: bool) -> Option<Vec<String>> {
        Some(hold_command(package, hold))
    }
}

fn hold_command(package: &str, hold: bool) -> Vec<String> {
    let flag = if hold { "--hold" } else { "--unhold" };
    command_for(&["snap", "refresh", flag], &[package.to_string()])
}

/// How a hold ending at `until` (RFC 3339) reads: a hold without an end is one that ends centuries from now.
fn held_until(until: &str) -> String {
    let year: Option<u32> = until.get(..4).and_then(|year| year.parse().ok());
    match (year, until.get(..10)) {
        (Some(year), Some(day)) if year < 2100 => format!("refreshes held with snap refresh --hold until {day}"),
        _ => "refreshes held with snap refresh --hold".to_string(),
    }
}

/// `snap refresh <names>` through the root helper (D54, D59). snapd fetches what it needs and can tell nothing ahead.
impl PackageUpgrade for SnapSource {
    fn upgrade_command(&self, _: &Host, packages: &[UpgradeTo]) -> Option<Vec<String>> {
        Some(refresh_command(packages))
    }

    fn system_command(&self, _: &Host) -> Option<Vec<String>> {
        None
    }
}

fn refresh_command(packages: &[UpgradeTo]) -> Vec<String> {
    let names: Vec<String> = packages.iter().map(|to| to.package.clone()).collect();
    command_for(&["snap", "refresh"], &names)
}

/// A snap the store has a newer revision of, from `/v2/find?select=refresh`.
#[derive(Deserialize)]
struct Candidate {
    name: String,
    version: String,
    revision: String,
    channel: Option<String>,
}

/// snapd changes snaps for root without asking, and for anyone else only after polkit says yes; but `snap` lets polkit
/// ask only when its standard input is a terminal, which Housekeeper's steps never have. So the root helper runs it
/// (D54).
impl PackageRemoval for SnapSource {
    fn tool(&self) -> &'static str {
        "snap"
    }

    /// `snap list <name>` exits 0 only for an installed snap.
    fn is_installed(&self, host: &Host, package: &str) -> Result<bool, SourceError> {
        Ok(host.run(&Cmd::new("snap").args(["list", package]))?.success())
    }

    fn command(&self, packages: &[String]) -> Vec<String> {
        command_for(&["snap", "remove"], packages)
    }
}

/// With the store's signatures for it (the `.assert` file `snap download` saves next to it), they are acknowledged
/// first and the snap installs as the store's. Without them only `--dangerous` installs it, which skips the signature
/// check.
impl PackageInstall for SnapSource {
    fn formats(&self) -> &'static [&'static str] {
        &["snap"]
    }

    fn install_command(&self, host: &Host, file: &Path) -> Result<Vec<String>, SourceError> {
        let signed = host.exists(file.with_extension(ASSERTIONS));
        let flags: &[&str] = if signed {
            &["snap", "install"]
        } else {
            &["snap", "install", "--dangerous"]
        };
        Ok(command_for(flags, &[path_arg(host, file)]))
    }

    fn companion(&self) -> Option<&'static str> {
        Some(ASSERTIONS)
    }

    fn before_install(&self, host: &Host, file: &Path) -> Option<Vec<String>> {
        let assertions = file.with_extension(ASSERTIONS);
        host.exists(&assertions)
            .then(|| command_for(&["snap", "ack"], &[path_arg(host, &assertions)]))
    }
}

/// The name ending of the store's signatures for a downloaded snap.
const ASSERTIONS: &str = "assert";

impl Remover for SnapSource {
    /// `snap remove <name>`, by the root helper.
    fn plan(&self, _host: &Host, package: &Package) -> Result<RemovalPlan, SourceError> {
        Ok(removal(self, &package.name))
    }
}

impl FileInstaller for SnapSource {
    /// `snap install`, by the root helper, after `snap ack` of the store's signatures when they came with it.
    fn plan(&self, host: &Host, file: &InstallFile<'_>) -> Result<InstallPlan, SourceError> {
        let argv = self.install_command(host, file.path)?;
        let plan = InstallPlan::new(vec![Step::install_package_file(self.tool(), file.path, argv)]);
        Ok(match self.before_install(host, file.path) {
            Some(ack) => plan.caution(format!(
                "the Snap Store's signatures beside it are acknowledged first ({})",
                ack.join(" ")
            )),
            None => plan.caution(
                "installed with --dangerous: no Snap Store signature (no .assert file next to it), so nobody vouches \
                 for where it came from",
            ),
        })
    }
}

impl Dependants for SnapSource {
    fn dependants(&self, host: &Host, package: &Package) -> Result<Vec<String>, SourceError> {
        let socket = host.real_path(SOCKET);
        let snaps: Vec<Snap> = get(&socket, "/v2/snaps")?;
        let connections: Connections = get(&socket, "/v2/connections")?;
        Ok(dependants_of(&package.name, &snaps, &connections))
    }
}

/// The snaps that run on `target` as their base, or plug into a `content` slot it offers (GNOME/KDE runtimes,
/// themes), sorted and without `target`.
fn dependants_of(target: &str, snaps: &[Snap], connections: &Connections) -> Vec<String> {
    let on_base = snaps.iter().filter(|snap| match snap.base.as_deref() {
        Some(base) => base == target,
        // App snaps that name no base run on `core`.
        None => snap.snap_type == "app" && target == "core",
    });
    let plugged = connections
        .established
        .iter()
        .filter(|connection| connection.interface == "content" && connection.slot.snap == target)
        .map(|connection| connection.plug.snap.clone());
    let mut names: Vec<String> = on_base.map(|snap| snap.name.clone()).chain(plugged).collect();
    names.retain(|name| name != target);
    names.sort();
    names.dedup();
    names
}

/// One entry of `/v2/changes`; snapd numbers them in order, as strings.
#[derive(Deserialize)]
struct Change {
    id: String,
}

#[derive(Deserialize)]
struct SystemInfo {
    version: String,
}

#[derive(Deserialize)]
struct Envelope<T> {
    #[serde(rename = "status-code")]
    status_code: u16,
    result: T,
}

#[derive(Deserialize)]
struct Snap {
    name: String,
    title: Option<String>,
    summary: Option<String>,
    version: Option<String>,
    #[serde(rename = "type")]
    snap_type: String,
    #[serde(rename = "installed-size")]
    installed_size: Option<u64>,
    #[serde(rename = "install-date")]
    install_date: Option<String>,
    #[serde(rename = "tracking-channel")]
    tracking_channel: Option<String>,
    publisher: Option<Publisher>,
    #[serde(default)]
    apps: Vec<App>,
    /// The base snap this snap runs on; absent for bases, snapd and app snaps on the original `core`.
    base: Option<String>,
    /// `strict`, `devmode` or `classic`.
    confinement: Option<String>,
    /// When `snap refresh --hold` of this snap ends (RFC 3339); absent when it is not held.
    #[serde(default)]
    hold: Option<String>,
}

#[derive(Deserialize)]
struct Publisher {
    #[serde(rename = "display-name")]
    display_name: String,
    validation: Option<String>,
}

#[derive(Deserialize)]
struct App {
    name: String,
    /// The app's AppStream ID, when the snap declares one.
    #[serde(rename = "common-id")]
    common_id: Option<String>,
}

/// The `result` of `GET /v2/connections`: by default only the established connections are of interest.
#[derive(Deserialize)]
struct Connections {
    #[serde(default)]
    established: Vec<Connection>,
}

#[derive(Deserialize)]
struct Connection {
    interface: String,
    slot: SnapRef,
    plug: SnapRef,
}

/// The snap end of a plug or slot.
#[derive(Deserialize)]
struct SnapRef {
    snap: String,
}

impl Snap {
    fn into_package(self) -> Package {
        let mut package = Package::new(ID, &self.name, &self.name, Scope::System);
        // snapd falls back to the name when a snap has no title.
        package.title = self.title.filter(|title| *title != self.name);
        package.summary = self.summary.filter(|s| !s.is_empty());
        package.version = self.version;
        package.size_bytes = self.installed_size;
        package.installed_at = self.install_date.as_deref().and_then(parse_rfc3339);
        package.origin = Some(origin(self.publisher.as_ref(), self.tracking_channel.as_deref()));
        package.location = Some(PathBuf::from("/snap").join(&self.name).join("current"));
        package.commands = self
            .apps
            .iter()
            .map(|app| {
                if app.name == self.name {
                    app.name.clone()
                } else {
                    format!("{}.{}", self.name, app.name)
                }
            })
            .collect();
        package.app_ids = self.apps.iter().filter_map(|app| app.common_id.clone()).collect();
        package.app_ids.retain(|id| !id.is_empty());
        package.app_ids.sort();
        package.app_ids.dedup();
        // A confined snap (strict, or devmode, which only stops enforcing it) gets its own `$HOME` and XDG folders in
        // `~/snap/<name>`; a classic snap uses the real ones.
        package.sandboxed = matches!(self.confinement.as_deref(), Some("strict" | "devmode"));
        (package.kind, package.reason, package.protected) = match self.snap_type.as_str() {
            "snapd" => (
                PackageKind::Runtime,
                InstallReason::System,
                Some("it runs every snap".to_string()),
            ),
            kind @ ("os" | "kernel" | "gadget") => (
                PackageKind::Runtime,
                InstallReason::System,
                Some(format!("the system runs on its {kind} snap")),
            ),
            "base" => (PackageKind::Runtime, InstallReason::Dependency, None),
            // App snaps without commands are content providers (themes, GNOME/KDE runtimes) other snaps plug into.
            "app" if self.apps.is_empty() => (PackageKind::Runtime, InstallReason::Dependency, None),
            _ => (PackageKind::App, InstallReason::Explicit, None),
        };
        package
    }
}

fn origin(publisher: Option<&Publisher>, channel: Option<&str>) -> String {
    let mut origin = String::from("Snap Store");
    if let Some(publisher) = publisher {
        origin.push_str(", ");
        origin.push_str(&publisher.display_name);
        if matches!(publisher.validation.as_deref(), Some("verified" | "starred")) {
            origin.push_str(" (verified)");
        }
    }
    if let Some(channel) = channel {
        origin.push_str(", ");
        origin.push_str(channel);
    }
    origin
}

/// GET `path` from snapd and return the `result` of its JSON envelope.
fn get<T: for<'de> Deserialize<'de>>(socket: &Path, path: &str) -> Result<T, SourceError> {
    get_within(socket, path, TIMEOUT)
}

/// [`get`], waiting at most `timeout` for each read and write: questions snapd passes to the store take longer.
fn get_within<T: for<'de> Deserialize<'de>>(socket: &Path, path: &str, timeout: Duration) -> Result<T, SourceError> {
    let what = format!("snapd {path}");
    let io = |e| SourceError::io(socket, e);
    let mut stream = UnixStream::connect(socket).map_err(io)?;
    stream.set_read_timeout(Some(timeout)).map_err(io)?;
    stream.set_write_timeout(Some(timeout)).map_err(io)?;
    // HTTP/1.0: snapd answers with Content-Length or closes the connection, never chunked.
    let request = format!("GET {path} HTTP/1.0\r\nHost: localhost\r\n\r\n");
    stream.write_all(request.as_bytes()).map_err(io)?;
    let mut response = Vec::new();
    stream.read_to_end(&mut response).map_err(io)?;

    let split = response
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| SourceError::parse(&what, "no end of HTTP headers"))?;
    let body = &response[split + 4..];
    let envelope: Envelope<serde_json::Value> =
        serde_json::from_slice(body).map_err(|e| SourceError::parse(&what, e.to_string()))?;
    if envelope.status_code != 200 {
        let message = envelope.result.get("message").and_then(|m| m.as_str()).unwrap_or("");
        return Err(SourceError::parse(
            &what,
            format!("status {}: {message}", envelope.status_code),
        ));
    }
    serde_json::from_value(envelope.result).map_err(|e| SourceError::parse(&what, e.to_string()))
}

/// Seconds since the Unix epoch of an RFC 3339 timestamp such as `2026-11-09T11:47:23.930407791+05:00`.
fn parse_rfc3339(text: &str) -> Option<i64> {
    let (date, time) = text.split_once(['T', 't', ' '])?;
    let mut date_parts = date.splitn(3, '-').map(str::parse::<i64>);
    let (year, month, day) = (
        date_parts.next()?.ok()?,
        date_parts.next()?.ok()?,
        date_parts.next()?.ok()?,
    );

    let (clock, offset_seconds) = if let Some(clock) = time.strip_suffix(['Z', 'z']) {
        (clock, 0)
    } else {
        let sign_at = time.rfind(['+', '-'])?;
        let (clock, offset) = time.split_at(sign_at);
        let sign = if offset.starts_with('-') { -1 } else { 1 };
        let (hours, minutes) = offset[1..].split_once(':')?;
        (
            clock,
            sign * (hours.parse::<i64>().ok()? * 3600 + minutes.parse::<i64>().ok()? * 60),
        )
    };
    let clock = clock.split('.').next()?;
    let mut clock_parts = clock.splitn(3, ':').map(str::parse::<i64>);
    let (hour, minute, second) = (
        clock_parts.next()?.ok()?,
        clock_parts.next()?.ok()?,
        clock_parts.next()?.ok()?,
    );
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second - offset_seconds)
}

/// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;
    use housekeeper_core::Tier;
    use housekeeper_core::testing::{FakeRunner, Fixture};
    use std::os::unix::net::UnixListener;
    use std::thread;

    const SNAPS: &str = r#"{"type":"sync","status-code":200,"status":"OK","result":[
{"name":"firefox","title":"firefox","summary":"Mozilla Firefox web browser","version":"159.0.1-1","revision":"9171",
 "channel":"latest/stable","tracking-channel":"latest/stable/ubuntu-24.04","installed-size":298881024,
 "install-date":"2026-11-09T11:47:23.930407791+05:00","type":"app","base":"core24",
 "publisher":{"id":"OgeoZuqQpVvSr9eGKJzNCrFGSaKXpkey","username":"mozilla","display-name":"Mozilla","validation":"verified"},
 "apps":[{"snap":"firefox","name":"firefox","common-id":"org.mozilla.firefox"},{"snap":"firefox","name":"geckodriver"}],"confinement":"strict"},
{"name":"core24","title":"Core 24 base snap","summary":"Snap runtime environment","version":"20260824","type":"base",
 "installed-size":70033408,"install-date":"2026-09-18T19:59:40.40037538+05:00","tracking-channel":"latest/stable",
 "publisher":{"display-name":"Canonical","validation":"verified"}},
{"name":"snapd","title":"snapd","version":"2.77.1","type":"snapd","apps":[],
 "publisher":{"display-name":"Canonical","validation":"verified"}},
{"name":"gtk-common-themes","title":"gtk-common-themes","version":"0.1-81-g442e511","type":"app",
 "publisher":{"display-name":"Canonical","validation":"verified"}},
{"name":"hello-world","summary":"","version":"6.4","type":"app","apps":[{"name":"hello-world"},{"name":"evil"}],
 "publisher":{"display-name":"Canonical Ltd.","validation":"unproven"},"tracking-channel":"latest/edge"},
{"name":"sublime-merge","title":"Sublime Merge","version":"2121","type":"app","base":"core22",
 "apps":[{"name":"sublime-merge"}],"publisher":{"display-name":"Snapcrafters","validation":"starred"},
 "confinement":"classic"}
]}"#;

    const CONNECTIONS: &str = r#"{"type":"sync","status-code":200,"status":"OK","result":{"established":[
{"slot":{"snap":"gtk-common-themes","slot":"gtk-3-themes"},"plug":{"snap":"firefox","plug":"gtk-3-themes"},
 "interface":"content","plug-attrs":{"content":"gtk-3-themes","default-provider":"gtk-common-themes",
 "target":"$SNAP/data-dir/themes"},"slot-attrs":{"content":"gtk-3-themes","source":{"read":["$SNAP/share/themes/Yaru"]}}},
{"slot":{"snap":"snapd","slot":"network"},"plug":{"snap":"firefox","plug":"network"},"interface":"network"},
{"slot":{"snap":"gtk-common-themes","slot":"icon-themes"},"plug":{"snap":"gtk-common-themes","plug":"icon-themes"},
 "interface":"content"}
],"plugs":[],"slots":[]}}"#;

    /// Serves one canned HTTP response on the fixture's snapd socket.
    fn serve(fixture: &Fixture, response: String) -> thread::JoinHandle<String> {
        fixture.dir("/run");
        let host = fixture.host(FakeRunner::new());
        let listener = UnixListener::bind(host.real_path(SOCKET)).unwrap();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() == 1 {
                request.push(byte[0]);
            }
            stream.write_all(response.as_bytes()).unwrap();
            String::from_utf8_lossy(&request).into_owned()
        })
    }

    fn http(body: &str) -> String {
        format!(
            "HTTP/1.0 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    fn scan() -> Vec<Package> {
        let fixture = Fixture::new();
        let server = serve(&fixture, http(SNAPS));
        let packages = SnapSource
            .inventory(&fixture.host(FakeRunner::new()), &ScanContext::default())
            .unwrap();
        assert!(server.join().unwrap().starts_with("GET /v2/snaps HTTP/1.0\r\n"));
        packages
    }

    fn find<'a>(packages: &'a [Package], id: &str) -> &'a Package {
        packages.iter().find(|p| p.id == id).unwrap()
    }

    #[test]
    fn removal_is_snap_remove_by_the_root_helper() {
        let packages = scan();
        let fixture = Fixture::new();
        let plan = Remover::plan(
            &SnapSource,
            &fixture.host(FakeRunner::new()),
            find(&packages, "firefox"),
        )
        .unwrap();
        assert_eq!(
            plan,
            RemovalPlan::new(
                Tier::PackageManager,
                vec![Step::remove_packages(
                    "snap",
                    vec!["firefox".into()],
                    vec!["snap".into(), "remove".into(), "firefox".into()]
                )]
            )
        );
    }

    #[test]
    fn app_snaps_with_their_commands() {
        let packages = scan();
        let firefox = find(&packages, "firefox");
        assert_eq!(
            (firefox.kind, firefox.reason),
            (PackageKind::App, InstallReason::Explicit)
        );
        assert_eq!(firefox.title, None, "title equal to the name adds nothing");
        assert_eq!(firefox.version.as_deref(), Some("159.0.1-1"));
        assert_eq!(firefox.size_bytes, Some(298_881_024));
        assert_eq!(firefox.installed_at, Some(1_794_206_843));
        assert_eq!(firefox.commands, ["firefox", "firefox.geckodriver"]);
        assert_eq!(firefox.app_ids, ["org.mozilla.firefox"]);
        assert_eq!(
            firefox.origin.as_deref(),
            Some("Snap Store, Mozilla (verified), latest/stable/ubuntu-24.04")
        );
        assert_eq!(firefox.location.as_deref(), Some(Path::new("/snap/firefox/current")));
    }

    #[test]
    fn confined_snaps_are_sandboxed_and_classic_ones_are_not() {
        let packages = scan();
        assert!(
            find(&packages, "firefox").sandboxed,
            "strict: its settings are under ~/snap/firefox"
        );
        assert!(
            !find(&packages, "sublime-merge").sandboxed,
            "classic: it writes the real ~/.config/sublime-merge"
        );
    }

    #[test]
    fn bases_content_snaps_and_snapd_are_not_user_apps() {
        let packages = scan();
        let core = find(&packages, "core24");
        assert_eq!(
            (core.kind, core.reason),
            (PackageKind::Runtime, InstallReason::Dependency)
        );
        assert_eq!(core.title.as_deref(), Some("Core 24 base snap"));
        let themes = find(&packages, "gtk-common-themes");
        assert_eq!(
            (themes.kind, themes.reason),
            (PackageKind::Runtime, InstallReason::Dependency)
        );
        let snapd = find(&packages, "snapd");
        assert_eq!(snapd.reason, InstallReason::System);
        assert_eq!(snapd.protected.as_deref(), Some("it runs every snap"));
        assert_eq!(core.protected, None);
    }

    #[test]
    fn unverified_publishers_are_not_marked_verified() {
        let packages = scan();
        let hello = find(&packages, "hello-world");
        assert_eq!(hello.origin.as_deref(), Some("Snap Store, Canonical Ltd., latest/edge"));
        assert_eq!(hello.summary, None);
        assert_eq!(hello.installed_at, None);
    }

    #[test]
    fn snapd_errors_are_reported() {
        let fixture = Fixture::new();
        let body = r#"{"type":"error","status-code":401,"status":"Unauthorized","result":{"message":"access denied"}}"#;
        let server = serve(&fixture, http(body).replace("200 OK", "401 Unauthorized"));
        let err = SnapSource
            .inventory(&fixture.host(FakeRunner::new()), &ScanContext::default())
            .unwrap_err();
        server.join().unwrap();
        assert!(err.to_string().contains("access denied"), "{err}");
    }

    #[test]
    fn the_store_names_each_newer_revision_with_its_channel() {
        // firefox and snap-store as `/v2/find?select=refresh` gave them on Ubuntu 26.04 (the fields read); core24 is
        // written for the test: a new revision that keeps its version.
        let refresh = r#"{"type":"sync","status-code":200,"status":"OK","result":[
{"name":"firefox","version":"161.0-1","revision":"9269","channel":"latest/stable/ubuntu-24.04","type":"app"},
{"name":"core24","version":"20260824","revision":"2307","channel":"latest/stable","type":"base"},
{"name":"snap-store","version":"0+git.bbc2ed78","revision":"1522","channel":"2/stable","type":"app"}
]}"#;
        let installed = scan();
        let fixture = Fixture::new();
        let server = serve(&fixture, http(refresh));
        let checked = Updater::check(&SnapSource, &fixture.host(FakeRunner::new()), &installed).unwrap();
        assert!(
            server
                .join()
                .unwrap()
                .starts_with("GET /v2/find?select=refresh HTTP/1.0\r\n")
        );

        let found: Vec<(&str, Option<&str>, &str, Option<&str>)> = checked
            .updates
            .iter()
            .map(|u| {
                (
                    u.id.as_str(),
                    u.installed.as_deref(),
                    u.version.as_str(),
                    u.origin.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                (
                    "firefox",
                    Some("159.0.1-1"),
                    "161.0-1",
                    Some("latest/stable/ubuntu-24.04")
                ),
                (
                    "core24",
                    Some("20260824"),
                    "20260824 (revision 2307)",
                    Some("latest/stable")
                ),
            ],
            "a snap that is not installed is left out"
        );
        assert!(checked.data_from.is_some());
    }

    #[test]
    fn a_store_that_cannot_be_reached_fails_the_check_with_snapds_reason() {
        let fixture = Fixture::new();
        let body = r#"{"type":"error","status-code":500,"status":"Internal Server Error","result":{"message":"cannot list updates: Post \"https://api.snapcraft.io/v2/snaps/refresh\": context deadline exceeded"}}"#;
        let server = serve(&fixture, http(body).replace("200 OK", "500 Internal Server Error"));
        let err = Updater::check(&SnapSource, &fixture.host(FakeRunner::new()), &[]).unwrap_err();
        server.join().unwrap();
        assert!(err.to_string().contains("cannot list updates"), "{err}");
    }

    #[test]
    fn snaps_are_refreshed_by_the_root_helper() {
        let installed = scan();
        let firefox = installed.iter().find(|p| p.id == "firefox").unwrap();
        let update = Update::of(firefox, "161.0-1");
        let plan = Updater::plan(
            &SnapSource,
            &Fixture::new().host(FakeRunner::new()),
            &installed,
            &[update],
        )
        .unwrap();
        assert_eq!(
            plan.steps,
            [Step::upgrade_packages(
                "snap",
                vec![UpgradeTo {
                    package: "firefox".into(),
                    version: "161.0-1".into()
                }],
                vec!["snap".into(), "refresh".into(), "firefox".into()]
            )]
        );
    }

    #[test]
    fn a_hold_without_an_end_reads_as_held_and_one_with_an_end_names_its_day() {
        // snapd keeps a hold without a duration as one ending centuries from now.
        assert_eq!(
            held_until("2315-07-02T16:05:28+01:00"),
            "refreshes held with snap refresh --hold"
        );
        assert_eq!(
            held_until("2026-12-24T10:00:00Z"),
            "refreshes held with snap refresh --hold until 2026-12-24"
        );
        assert_eq!(
            Holds::plan(&SnapSource, &Fixture::new().host(FakeRunner::new()), &scan()[0], true)
                .unwrap()
                .steps[0]
                .by,
            housekeeper_core::Actor::Helper,
            "snap changes need root without a terminal (D54)"
        );
    }

    #[test]
    fn probe_without_socket_is_unavailable_and_with_socket_reads_the_version() {
        let fixture = Fixture::new();
        assert!(matches!(
            SnapSource.probe(&fixture.host(FakeRunner::new())),
            Availability::Unavailable { .. }
        ));
        let body = r#"{"type":"sync","status-code":200,"result":{"series":"16","version":"2.77.1+ubuntu26.04.2"}}"#;
        let server = serve(&fixture, http(body));
        assert_eq!(
            SnapSource.probe(&fixture.host(FakeRunner::new())),
            Availability::Available {
                version: Some("2.77.1+ubuntu26.04.2".into())
            }
        );
        assert!(server.join().unwrap().starts_with("GET /v2/system-info "));
    }

    #[test]
    fn dependants_run_on_the_base_or_plug_into_its_content() {
        let snaps: Envelope<Vec<Snap>> = serde_json::from_str(SNAPS).unwrap();
        let connections: Envelope<Connections> = serde_json::from_str(CONNECTIONS).unwrap();
        let dependants = |target: &str| dependants_of(target, &snaps.result, &connections.result);
        assert_eq!(dependants("core24"), ["firefox"]);
        assert_eq!(
            dependants("gtk-common-themes"),
            ["firefox"],
            "a snap is not its own dependant"
        );
        assert_eq!(
            dependants("core"),
            ["gtk-common-themes", "hello-world"],
            "no base means core"
        );
        assert!(dependants("snapd").is_empty(), "only content connections count");
        assert!(dependants("firefox").is_empty());
    }

    #[test]
    fn rfc3339_timestamps() {
        assert_eq!(parse_rfc3339("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_rfc3339("2026-11-09T11:47:23.930407791+05:00"),
            Some(1_794_206_843)
        );
        assert_eq!(parse_rfc3339("2026-11-09T06:47:23Z"), Some(1_794_206_843));
        assert_eq!(parse_rfc3339("2026-11-09T01:17:23-05:30"), Some(1_794_206_843));
        assert_eq!(parse_rfc3339("2024-02-29T00:00:00Z"), Some(1_709_164_800));
        assert_eq!(parse_rfc3339("0001-01-01T00:00:00Z"), Some(-62_135_596_800));
        assert_eq!(parse_rfc3339("not a date"), None);
        assert_eq!(parse_rfc3339("2026-13-01T00:00:00Z"), None);
    }

    #[test]
    fn a_snap_file_is_read_from_its_snap_yaml() {
        use crate::formats::test_support::inspect;
        let yaml = "name: hello\nversion: '6.4'\nsummary: says hello\narchitectures:\n  - s390x\napps:\n  hello:\n    \
                    command: bin/hello\n";
        let found = inspect("ID=ubuntu\n", "hello_29.snap", b"hsqs\0\0", |real| {
            FakeRunner::new().respond(&format!("unsquashfs -cat {real} meta/snap.yaml"), yaml)
        })
        .unwrap();
        let package = found.package.unwrap();
        assert_eq!(package.name.as_deref(), Some("hello"));
        assert_eq!(package.version.as_deref(), Some("6.4"));
        assert_eq!(package.arch.as_deref(), Some("s390x"));

        assert_eq!(only_architecture("architectures: [amd64, arm64]\n"), None);
        assert_eq!(only_architecture("architectures: [all]\n"), Some("all"));
        assert_eq!(only_architecture("name: x\n"), None);
    }

    #[test]
    fn a_snap_with_its_store_signatures_is_acknowledged_and_one_without_is_flagged_dangerous() {
        let fixture = Fixture::new();
        fixture.file("/home/user/Downloads/hello_29.snap", "hsqs");
        fixture.file("/home/user/Downloads/hello_29.assert", "type: account-key");
        fixture.file("/home/user/Downloads/local_1.snap", "hsqs");
        let host = fixture.host(FakeRunner::new());
        let path = |name: &str| Path::new("/home/user/Downloads").join(name);
        let plan = |name: &str| {
            let path = path(name);
            let file = InstallFile {
                path: &path,
                format: "snap",
                package: None,
                replacing: None,
            };
            FileInstaller::plan(&SnapSource, &host, &file).unwrap()
        };
        let real = |name: &str| path_arg(&host, &path(name));
        let signed = plan("hello_29.snap");
        assert_eq!(
            signed.steps,
            [Step::install_package_file(
                "snap",
                path("hello_29.snap"),
                vec!["snap".into(), "install".into(), real("hello_29.snap")]
            )]
        );
        assert_eq!(
            signed.cautions,
            [format!(
                "the Snap Store's signatures beside it are acknowledged first (snap ack {})",
                real("hello_29.assert")
            )]
        );
        let local = plan("local_1.snap");
        assert_eq!(
            local.steps,
            [Step::install_package_file(
                "snap",
                path("local_1.snap"),
                vec![
                    "snap".into(),
                    "install".into(),
                    "--dangerous".into(),
                    real("local_1.snap")
                ]
            )]
        );
        assert!(local.cautions[0].contains("--dangerous"), "{:?}", local.cautions);
    }

    #[test]
    fn fingerprint_is_the_latest_change_id_and_none_without_snapd() {
        let fixture = Fixture::new();
        assert_eq!(SnapSource.fingerprint(&fixture.host(FakeRunner::new())), None);
        let body = r#"{"type":"sync","status-code":200,"result":[{"id":"9","kind":"install-snap","status":"Done"},
{"id":"12","kind":"refresh-snap","status":"Done"},{"id":"10","kind":"remove-snap","status":"Done"}]}"#;
        let server = serve(&fixture, http(body));
        assert_eq!(
            SnapSource.fingerprint(&fixture.host(FakeRunner::new())),
            Some("12".into())
        );
        assert!(server.join().unwrap().starts_with("GET /v2/changes?select=all "));
    }
}

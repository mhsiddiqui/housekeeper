//! The machine sources read from.
//!
//! Every path a source works with is a *logical* absolute path (`/var/lib/dpkg/status`, `/home/ana/.cargo`).
//! `Host` maps it onto the real file system under its root, which is `/` normally and a fixture directory in tests.
//! Paths a source reports back (`Package::location`) are therefore always logical.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Read, Seek, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use sha1::Sha1;
use sha2::{Digest, Sha256};

use crate::command::{Cmd, CommandRunner, Output, RunError, SystemRunner};
use crate::source::SourceError;
use crate::web::{HttpsClient, Offline, WebClient};

/// How many symlinks are followed before giving up, as Linux does (`ELOOP`).
pub(crate) const MAX_LINKS: usize = 40;

/// A directory entry, with a logical path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    /// What the entry is, following symlinks; `None` for a dangling symlink.
    pub file_type: Option<FileType>,
    pub is_symlink: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileType {
    File { executable: bool },
    Dir,
    Other,
}

pub struct Host {
    root: PathBuf,
    home: PathBuf,
    vars: HashMap<String, String>,
    runner: Arc<dyn CommandRunner>,
    web: Arc<dyn WebClient>,
}

impl Host {
    /// The machine this process runs on, as the current user, with web access (D61).
    pub fn local() -> Self {
        let vars: HashMap<String, String> = std::env::vars().collect();
        let home = vars.get("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from);
        let runner = SystemRunner::new(vars.get("PATH").map(String::as_str));
        Self::new("/", home, vars, Arc::new(runner)).with_web(Arc::new(HttpsClient::new()))
    }

    /// A host without web access; [`Host::with_web`] gives it some.
    pub fn new(
        root: impl Into<PathBuf>,
        home: impl Into<PathBuf>,
        vars: HashMap<String, String>,
        runner: Arc<dyn CommandRunner>,
    ) -> Self {
        Self {
            root: root.into(),
            home: home.into(),
            vars,
            runner,
            web: Arc::new(Offline),
        }
    }

    /// This host, looking things up on the web through `web`.
    pub fn with_web(mut self, web: Arc<dyn WebClient>) -> Self {
        self.web = web;
        self
    }

    pub(crate) fn web(&self) -> &dyn WebClient {
        self.web.as_ref()
    }

    /// The user's home directory (logical path).
    pub fn home(&self) -> &Path {
        &self.home
    }

    pub fn var(&self, name: &str) -> Option<&str> {
        self.vars
            .get(name)
            .map(String::as_str)
            .filter(|value| !value.is_empty())
    }

    /// Every environment variable this host was given, in no order.
    pub fn vars(&self) -> impl Iterator<Item = (&str, &str)> {
        self.vars.iter().map(|(name, value)| (name.as_str(), value.as_str()))
    }

    /// A directory from an environment variable if set to an absolute path, otherwise `home/fallback`.
    pub fn dir_from_var(&self, var: &str, fallback: &str) -> PathBuf {
        match self.var(var) {
            Some(value) if value.starts_with('/') => PathBuf::from(value),
            _ => self.home.join(fallback),
        }
    }

    /// `$XDG_DATA_HOME`, defaulting to `~/.local/share`.
    pub fn data_home(&self) -> PathBuf {
        self.dir_from_var("XDG_DATA_HOME", ".local/share")
    }

    /// `$XDG_STATE_HOME`, defaulting to `~/.local/state`: history and other state worth keeping between runs.
    pub fn state_home(&self) -> PathBuf {
        self.dir_from_var("XDG_STATE_HOME", ".local/state")
    }

    /// `$XDG_CACHE_HOME`, defaulting to `~/.cache`: what can be rebuilt, such as the last scan.
    pub fn cache_home(&self) -> PathBuf {
        self.dir_from_var("XDG_CACHE_HOME", ".cache")
    }

    /// Where the files an update downloads wait for their install: `$XDG_CACHE_HOME/housekeeper/downloads`. Only
    /// Housekeeper puts files here, each is removed once it is installed, and the desktop app empties the folder when
    /// it starts (`Housekeeper::clear_downloads`).
    pub fn update_downloads(&self) -> PathBuf {
        self.cache_home().join("housekeeper/downloads")
    }

    /// Real path of a logical path. Only for code that must hand a path to the OS (sockets, mmap).
    pub fn real_path(&self, logical: impl AsRef<Path>) -> PathBuf {
        let relative: PathBuf = logical
            .as_ref()
            .components()
            .filter(|c| matches!(c, Component::Normal(_)))
            .collect();
        self.root.join(relative)
    }

    pub fn exists(&self, path: impl AsRef<Path>) -> bool {
        self.resolve(path).exists()
    }

    pub fn is_dir(&self, path: impl AsRef<Path>) -> bool {
        self.resolve(path).is_dir()
    }

    pub fn read_to_string(&self, path: impl AsRef<Path>) -> Result<String, SourceError> {
        let path = path.as_ref();
        fs::read_to_string(self.resolve(path)).map_err(|e| SourceError::io(path, e))
    }

    /// Like `read_to_string`, but a missing file is `Ok(None)`.
    pub fn read_optional(&self, path: impl AsRef<Path>) -> Result<Option<String>, SourceError> {
        let path = path.as_ref();
        match fs::read_to_string(self.resolve(path)) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(SourceError::io(path, e)),
        }
    }

    /// Replaces the file at `path` with `contents` in one step (a temporary file beside it, then a rename), creating
    /// its folder. A reader sees the old file or the new one, never half of one.
    pub fn write_atomic(&self, path: impl AsRef<Path>, contents: &[u8]) -> Result<(), SourceError> {
        self.replace(path.as_ref(), contents, None)
    }

    /// Replaces the file at `path` with `contents` in one step like [`write_atomic`](Self::write_atomic), keeping the
    /// permissions the file had: for a file of the user's that a reviewed step changes (D63). A symlink is followed, so
    /// the file it points to changes and the link stays (a startup file kept with the user's dotfiles).
    pub fn rewrite(&self, path: impl AsRef<Path>, contents: &[u8]) -> Result<(), SourceError> {
        let path = self.canonical(path);
        let permissions = fs::metadata(self.real_path(&path)).ok().map(|meta| meta.permissions());
        self.replace(&path, contents, permissions)
    }

    fn replace(&self, path: &Path, contents: &[u8], permissions: Option<fs::Permissions>) -> Result<(), SourceError> {
        let real = self.real_path(path);
        let err = |e| SourceError::io(path, e);
        if let Some(dir) = real.parent() {
            fs::create_dir_all(dir).map_err(err)?;
        }
        let mut temporary = real.clone().into_os_string();
        temporary.push(format!(".tmp-{}", std::process::id()));
        let written = fs::write(&temporary, contents).and_then(|()| match permissions {
            Some(permissions) => fs::set_permissions(&temporary, permissions),
            None => Ok(()),
        });
        written.and_then(|()| fs::rename(&temporary, &real)).map_err(|e| {
            let _ = fs::remove_file(&temporary);
            err(e)
        })
    }

    /// Adds `contents` to the end of the file at `path` in one write, creating the file and its folder.
    pub fn append(&self, path: impl AsRef<Path>, contents: &[u8]) -> Result<(), SourceError> {
        let path = path.as_ref();
        let real = self.real_path(path);
        let err = |e| SourceError::io(path, e);
        if let Some(dir) = real.parent() {
            fs::create_dir_all(dir).map_err(err)?;
        }
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&real)
            .and_then(|mut file| file.write_all(contents))
            .map_err(err)
    }

    /// Creates the file at `path` with `contents` only if nothing is there yet (`false` when something is), creating
    /// its folder. Claiming a name this way cannot overwrite anything.
    pub fn create_new(&self, path: impl AsRef<Path>, contents: &[u8]) -> Result<bool, SourceError> {
        self.create(path.as_ref(), contents, false)
    }

    /// Like [`create_new`](Self::create_new), with a file only its owner can read and write (mode 600 on Unix): a
    /// copy of a file kept before a step changes it (D63).
    pub fn create_private(&self, path: impl AsRef<Path>, contents: &[u8]) -> Result<bool, SourceError> {
        self.create(path.as_ref(), contents, true)
    }

    fn create(&self, path: &Path, contents: &[u8], private: bool) -> Result<bool, SourceError> {
        let real = self.real_path(path);
        let err = |e| SourceError::io(path, e);
        if let Some(dir) = real.parent() {
            fs::create_dir_all(dir).map_err(err)?;
        }
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        if private {
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        }
        #[cfg(not(unix))]
        let _ = private;
        match options.open(&real) {
            Ok(mut file) => file.write_all(contents).map(|()| true).map_err(err),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(false),
            Err(e) => Err(err(e)),
        }
    }

    /// Moves `from` to `to` on the same file system, without following a symlink at `from` (the link itself moves).
    pub fn rename(&self, from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
        fs::rename(self.real_path(from), self.real_path(to))
    }

    pub fn remove_file(&self, path: impl AsRef<Path>) -> Result<(), SourceError> {
        let path = path.as_ref();
        fs::remove_file(self.real_path(path)).map_err(|e| SourceError::io(path, e))
    }

    pub fn create_dir_all(&self, path: impl AsRef<Path>) -> Result<(), SourceError> {
        let path = path.as_ref();
        fs::create_dir_all(self.real_path(path)).map_err(|e| SourceError::io(path, e))
    }

    /// Creates the folder at `path` and its parents; those it creates are writable by their owner alone (mode 755 on
    /// Unix, whatever the umask allows besides).
    pub fn create_owner_dir(&self, path: impl AsRef<Path>) -> Result<(), SourceError> {
        let path = path.as_ref();
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o755);
        builder
            .create(self.real_path(path))
            .map_err(|e| SourceError::io(path, e))
    }

    /// Makes `link` a symbolic link to `target` (a logical absolute path, written as it is), creating `link`'s folder.
    /// Fails when something is at `link` already.
    pub fn symlink(&self, target: impl AsRef<Path>, link: impl AsRef<Path>) -> Result<(), SourceError> {
        let link = link.as_ref();
        let real = self.real_path(link);
        let err = |e| SourceError::io(link, e);
        if let Some(dir) = real.parent() {
            fs::create_dir_all(dir).map_err(err)?;
        }
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(target.as_ref(), &real);
        #[cfg(not(unix))]
        let made = {
            let _ = target;
            Err::<(), _>(io::Error::from(io::ErrorKind::Unsupported))
        };
        made.map_err(err)
    }

    /// The SHA-256 checksum of the file at `path`, in lowercase hexadecimal as `sha256sum` prints it.
    pub fn sha256(&self, path: impl AsRef<Path>) -> Result<String, SourceError> {
        let path = path.as_ref();
        let file = fs::File::open(self.resolve(path)).map_err(|e| SourceError::io(path, e))?;
        copy_hashing::<Sha256>(file, io::sink()).map_err(|e| SourceError::io(path, e))
    }

    /// The SHA-1 checksum of the file at `path`, in lowercase hexadecimal: what a `.zsync` file names a build by
    /// (D61). Never to tell whether a file is genuine on its own.
    pub fn sha1(&self, path: impl AsRef<Path>) -> Result<String, SourceError> {
        let path = path.as_ref();
        let file = fs::File::open(self.resolve(path)).map_err(|e| SourceError::io(path, e))?;
        copy_hashing::<Sha1>(file, io::sink()).map_err(|e| SourceError::io(path, e))
    }

    /// Copies the file at `from` to a new file at `to` (nothing may be there yet; on Unix it gets mode 644), and
    /// returns the SHA-256 checksum of what was copied. A copy that fails is removed.
    pub fn copy_new(&self, from: impl AsRef<Path>, to: impl AsRef<Path>) -> Result<String, SourceError> {
        let (from, to) = (from.as_ref(), to.as_ref());
        let source = fs::File::open(self.resolve(from)).map_err(|e| SourceError::io(from, e))?;
        let real = self.real_path(to);
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o644);
        let target = options.open(&real).map_err(|e| SourceError::io(to, e))?;
        copy_hashing::<Sha256>(source, target).map_err(|e| {
            let _ = fs::remove_file(&real);
            SourceError::io(to, e)
        })
    }

    /// First `len` bytes of a file (fewer if the file is shorter).
    pub fn read_head(&self, path: impl AsRef<Path>, len: usize) -> Result<Vec<u8>, SourceError> {
        let path = path.as_ref();
        let file = fs::File::open(self.resolve(path)).map_err(|e| SourceError::io(path, e))?;
        let mut head = Vec::with_capacity(len);
        file.take(len as u64)
            .read_to_end(&mut head)
            .map_err(|e| SourceError::io(path, e))?;
        Ok(head)
    }

    /// `len` bytes of a file from `offset` on (fewer if the file ends first).
    pub fn read_at(&self, path: impl AsRef<Path>, offset: u64, len: usize) -> Result<Vec<u8>, SourceError> {
        let path = path.as_ref();
        let mut file = fs::File::open(self.resolve(path)).map_err(|e| SourceError::io(path, e))?;
        file.seek(io::SeekFrom::Start(offset))
            .map_err(|e| SourceError::io(path, e))?;
        let mut bytes = Vec::with_capacity(len);
        file.take(len as u64)
            .read_to_end(&mut bytes)
            .map_err(|e| SourceError::io(path, e))?;
        Ok(bytes)
    }

    /// Real path of a logical path, following a symlink in the last component within the root, so absolute link
    /// targets do not escape it.
    fn resolve(&self, path: impl AsRef<Path>) -> PathBuf {
        let mut path = path.as_ref().to_path_buf();
        for _ in 0..MAX_LINKS {
            match self.link_target(&path) {
                Some(target) => path = target,
                None => break,
            }
        }
        self.real_path(path)
    }

    /// Entries of a directory, sorted by name. A missing directory has no entries.
    pub fn read_dir(&self, dir: impl AsRef<Path>) -> Result<Vec<Entry>, SourceError> {
        let dir = dir.as_ref();
        let reader = match fs::read_dir(self.resolve(dir)) {
            Ok(reader) => reader,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(SourceError::io(dir, e)),
        };
        let mut entries = Vec::new();
        for entry in reader {
            let entry = entry.map_err(|e| SourceError::io(dir, e))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_symlink = entry.file_type().is_ok_and(|t| t.is_symlink());
            let file_type = self.metadata(dir.join(&name)).map(|meta| file_type_of(&meta));
            entries.push(Entry {
                path: dir.join(&name),
                name,
                file_type,
                is_symlink,
            });
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }

    /// Where a symlink points, as a logical absolute path. `None` if `path` is not a symlink.
    pub fn link_target(&self, path: impl AsRef<Path>) -> Option<PathBuf> {
        let path = path.as_ref();
        let target = fs::read_link(self.real_path(path)).ok()?;
        let joined = if target.is_absolute() {
            target
        } else {
            path.parent().unwrap_or(Path::new("/")).join(target)
        };
        Some(normalize(&joined))
    }

    /// Size, type and modification time, following symlinks within the root.
    pub fn metadata(&self, path: impl AsRef<Path>) -> Option<fs::Metadata> {
        fs::metadata(self.resolve(path)).ok()
    }

    /// What is at `path` itself, a symlink included as the link; `None` when nothing is there.
    pub fn symlink_metadata(&self, path: impl AsRef<Path>) -> Option<fs::Metadata> {
        fs::symlink_metadata(self.real_path(path)).ok()
    }

    /// What the path is, following symlinks within the root; `None` when nothing is there.
    pub fn file_type(&self, path: impl AsRef<Path>) -> Option<FileType> {
        self.metadata(path).map(|meta| file_type_of(&meta))
    }

    /// The path with every symlink in it resolved within the root, like `realpath` (a directory link such as
    /// `/bin → usr/bin` included). Parts that do not exist are kept as they are.
    pub fn canonical(&self, path: impl AsRef<Path>) -> PathBuf {
        self.canonical_within(path.as_ref(), 0)
    }

    fn canonical_within(&self, path: &Path, depth: usize) -> PathBuf {
        let mut out = PathBuf::from("/");
        for component in path.components() {
            match component {
                Component::Normal(part) => {
                    out.push(part);
                    if depth < MAX_LINKS {
                        if let Some(target) = self.link_target(&out) {
                            out = self.canonical_within(&target, depth + 1);
                        }
                    }
                }
                Component::ParentDir => {
                    out.pop();
                }
                Component::RootDir | Component::CurDir | Component::Prefix(_) => {}
            }
        }
        out
    }

    pub fn has_program(&self, name: &str) -> bool {
        self.runner.find_program(name).is_some()
    }

    pub fn run(&self, cmd: &Cmd) -> Result<Output, RunError> {
        self.runner.run(cmd)
    }

    /// Runs a command that must succeed and returns its standard output.
    pub fn run_ok(&self, cmd: &Cmd) -> Result<String, SourceError> {
        let output = self.runner.run(cmd)?;
        if output.success() {
            Ok(output.stdout)
        } else {
            Err(SourceError::CommandFailed {
                command: cmd.to_string(),
                code: output.code,
                stderr: output.stderr.trim().to_string(),
            })
        }
    }
}

fn file_type_of(meta: &fs::Metadata) -> FileType {
    if meta.is_dir() {
        FileType::Dir
    } else if meta.is_file() {
        FileType::File {
            executable: is_executable(meta),
        }
    } else {
        FileType::Other
    }
}

/// The SHA-256 checksum of `bytes`, in lowercase hexadecimal as `sha256sum` prints it.
pub fn sha256_of(bytes: &[u8]) -> String {
    copy_hashing::<Sha256>(bytes, io::sink()).unwrap_or_default()
}

/// Copies everything `from` reads to `to`, and returns its checksum by `D` in lowercase hexadecimal.
fn copy_hashing<D: Digest>(mut from: impl Read, mut to: impl Write) -> io::Result<String> {
    let mut hasher = D::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let read = match from.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        hasher.update(&buffer[..read]);
        to.write_all(&buffer[..read])?;
    }
    to.flush()?;
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut hex = String::with_capacity(2 * <D as Digest>::output_size());
    for byte in hasher.finalize() {
        hex.push(char::from(HEX[usize::from(byte >> 4)]));
        hex.push(char::from(HEX[usize::from(byte & 0xf)]));
    }
    Ok(hex)
}

/// Whether a file may be run: any of the Unix execute bits is set.
#[cfg(unix)]
pub(crate) fn is_executable(meta: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.is_file() && meta.permissions().mode() & 0o111 != 0
}

/// Whether a file may be run. Systems without execute bits have nothing finer to check, so every file counts.
#[cfg(not(unix))]
pub(crate) fn is_executable(meta: &fs::Metadata) -> bool {
    meta.is_file()
}

/// Resolves `.` and `..` without touching the file system.
pub(crate) fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::from("/");
    for component in path.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::ParentDir => {
                out.pop();
            }
            Component::RootDir | Component::CurDir | Component::Prefix(_) => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeRunner, Fixture};

    #[test]
    fn logical_paths_resolve_under_the_root() {
        let fixture = Fixture::new();
        fixture.file("/etc/os-release", "ID=test\n");
        let host = fixture.host(FakeRunner::new());
        assert_eq!(host.read_to_string("/etc/os-release").unwrap(), "ID=test\n");
        assert!(!host.exists("/etc/missing"));
        assert_eq!(host.read_optional("/etc/missing").unwrap(), None);
    }

    #[test]
    fn symlink_targets_are_logical_and_normalized() {
        let fixture = Fixture::new();
        fixture.file("/home/u/tools/pg/bin/psql", "");
        fixture.symlink("/home/u/.local/bin/psql", "../../tools/pg/bin/psql");
        fixture.symlink("/home/u/.local/bin/abs", "/home/u/tools/pg/bin/psql");
        let host = fixture.host(FakeRunner::new());
        assert_eq!(
            host.link_target("/home/u/.local/bin/psql").unwrap(),
            PathBuf::from("/home/u/tools/pg/bin/psql")
        );
        assert_eq!(
            host.link_target("/home/u/.local/bin/abs").unwrap(),
            PathBuf::from("/home/u/tools/pg/bin/psql")
        );
        let entries = host.read_dir("/home/u/.local/bin").unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().all(|e| e.is_symlink));
    }

    #[test]
    fn missing_directory_has_no_entries() {
        let host = Fixture::new().host(FakeRunner::new());
        assert!(host.read_dir("/opt").unwrap().is_empty());
    }
}

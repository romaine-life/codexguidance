//! The Go `os` calls `Reconcile` makes on Codex's home that netfs doesn't: `Remove`,
//! `MkdirAll`, `CreateTemp` and `Rename`, each as Go makes it and failing in Go's words;
//! and Go's `os.IsNotExist`.

use std::fmt;
use std::fs;
use std::io::{self, Write};

use netfs::filepath;

/// Go's `os.IsNotExist`: the system error inside, through netfs's wrapping, is "not
/// found" (on Windows: the file, the path, or the network path).
pub(crate) fn is_not_exist(e: &io::Error) -> bool {
    match errno(e) {
        Some(code) => {
            if cfg!(windows) {
                matches!(code, 2 | 3 | 53)
            } else {
                code == 2
            }
        }
        None => e.kind() == io::ErrorKind::NotFound && e.get_ref().is_none(),
    }
}

/// The system error number inside `e`, through a netfs `PathError`.
fn errno(e: &io::Error) -> Option<i32> {
    if let Some(code) = e.raw_os_error() {
        return Some(code);
    }
    let inner = e.get_ref()?;
    if let Some(p) = inner.downcast_ref::<netfs::PathError>() {
        return errno(&p.err);
    }
    if let Some(l) = inner.downcast_ref::<LinkError>() {
        return errno(&l.err);
    }
    None
}

/// Go's `*os.LinkError`: "<op> <old> <new>: <system's message>".
#[derive(Debug)]
pub(crate) struct LinkError {
    op: &'static str,
    old: String,
    new: String,
    err: io::Error,
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {} {}: {}",
            self.op,
            self.old,
            self.new,
            netfs::os_text(&self.err)
        )
    }
}

impl std::error::Error for LinkError {}

/// Go's `syscall.ENOTDIR`, which on Windows is ERROR_PATH_NOT_FOUND.
fn enotdir() -> io::Error {
    if cfg!(windows) {
        io::Error::from_raw_os_error(3)
    } else {
        io::Error::from_raw_os_error(20)
    }
}

/// Go's `os.Remove`: the name as a file, then as a folder; when both fail, the error that
/// fits what the name is, and a read-only file made writable and deleted, as Go does.
pub(crate) fn remove(name: &str) -> io::Result<()> {
    let e = match fs::remove_file(name) {
        Ok(()) => return Ok(()),
        Err(e) => e,
    };
    let e1 = match fs::remove_dir(name) {
        Ok(()) => return Ok(()),
        Err(e1) => e1,
    };
    match both_failed(name, e, e1) {
        None => Ok(()),
        Some(e) => Err(netfs::path_error("remove", name, e)),
    }
}

/// Which of the two errors Go returns, or none when its read-only retry deleted the file.
#[cfg(windows)]
fn both_failed(name: &str, e: io::Error, e1: io::Error) -> Option<io::Error> {
    use std::os::windows::fs::MetadataExt;
    const DIRECTORY: u32 = 0x10;
    const READONLY: u32 = 0x1;
    if e.raw_os_error() == e1.raw_os_error() {
        return Some(e);
    }
    let m = match fs::symlink_metadata(name) {
        Err(e2) => return Some(e2),
        Ok(m) => m,
    };
    let a = m.file_attributes();
    if a & DIRECTORY != 0 {
        return Some(e1);
    }
    if a & READONLY != 0 {
        let mut perm = m.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(false);
        if fs::set_permissions(name, perm).is_ok() {
            return fs::remove_file(name).err();
        }
    }
    Some(e)
}

#[cfg(not(windows))]
fn both_failed(_name: &str, e: io::Error, e1: io::Error) -> Option<io::Error> {
    // rmdir of a file fails with ENOTDIR, so any other rmdir error is the real one.
    if e1.raw_os_error() != Some(20) {
        return Some(e1);
    }
    Some(e)
}

/// Go's `os.MkdirAll`.
pub(crate) fn mkdir_all(path: &str) -> io::Result<()> {
    if let Ok(m) = fs::metadata(path) {
        if m.is_dir() {
            return Ok(());
        }
        return Err(netfs::path_error("mkdir", path, enotdir()));
    }
    let b = path.as_bytes();
    let is_sep = |c: u8| c == b'/' || (cfg!(windows) && c == b'\\');
    let mut i = b.len();
    while i > 0 && is_sep(b[i - 1]) {
        i -= 1;
    }
    while i > 0 && !is_sep(b[i - 1]) {
        i -= 1;
    }
    // Go's i is the separator's index, one before ours.
    let i = i.saturating_sub(1);
    let parent = &path[..i];
    if parent.len() > filepath::volume_name(path).len() {
        mkdir_all(parent)?;
    }
    if let Err(e) = fs::create_dir(path) {
        if fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) {
            return Ok(());
        }
        return Err(netfs::path_error("mkdir", path, e));
    }
    Ok(())
}

/// Go's `os.CreateTemp(dir, prefix+"*")` written with `b` and closed, then `os.Rename`d
/// onto `file`, the temporary file removed whatever happened (Go's atomicWrite).
pub(crate) fn atomic_write(file: &str, b: &[u8]) -> io::Result<()> {
    let dir = filepath::dir(file);
    let (name, mut f) = create_temp(&dir, ".guidance-")?;
    let result = (|| {
        f.write_all(b)
            .map_err(|e| netfs::path_error("write", &name, e))?;
        drop(f);
        rename(&name, file)
    })();
    let _ = remove(&name);
    result
}

fn create_temp(dir: &str, prefix: &str) -> io::Result<(String, fs::File)> {
    let mut base = dir.to_string();
    if !base.is_empty() && !base.ends_with(['/', std::path::MAIN_SEPARATOR]) {
        base.push(std::path::MAIN_SEPARATOR);
    }
    base.push_str(prefix);
    let mut tries = 0;
    loop {
        let name = format!("{base}{}", random_u32());
        let mut o = fs::OpenOptions::new();
        o.read(true).write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        match o.open(&name) {
            Ok(f) => return Ok((name, f)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                tries += 1;
                if tries < 10000 {
                    continue;
                }
                return Err(netfs::path_error(
                    "createtemp",
                    &format!("{base}*"),
                    io::Error::new(io::ErrorKind::AlreadyExists, "file already exists"),
                ));
            }
            Err(e) => return Err(netfs::path_error("open", &name, e)),
        }
    }
}

/// A random number for a temporary name, as Go's `nextRandom`.
fn random_u32() -> u32 {
    use std::hash::{BuildHasher, RandomState};
    RandomState::new().hash_one(std::time::SystemTime::now()) as u32
}

/// Go's `os.Rename`: on Windows MoveFileEx replacing the target, failing as a `LinkError`.
pub(crate) fn rename(old: &str, new: &str) -> io::Result<()> {
    let r = move_file(old, new);
    r.map_err(|err| {
        io::Error::new(
            err.kind(),
            LinkError {
                op: "rename",
                old: old.to_string(),
                new: new.to_string(),
                err,
            },
        )
    })
}

#[cfg(windows)]
fn move_file(old: &str, new: &str) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MoveFileExW};
    let wide = |s: &str| -> Vec<u16> { long_path(s).encode_utf16().chain([0]).collect() };
    let (o, n) = (wide(old), wide(new));
    // SAFETY: both are NUL-terminated wide strings that live through the call.
    if unsafe { MoveFileExW(o.as_ptr(), n.as_ptr(), MOVEFILE_REPLACE_EXISTING) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Go's `fixLongPath`: an absolute path of 248 characters or more gets the `\\?\` prefix.
#[cfg(windows)]
fn long_path(p: &str) -> String {
    if p.len() < 248 || !filepath::is_abs(p) || p.starts_with(r"\\?\") || p.starts_with(r"\\.\") {
        return p.to_string();
    }
    let clean = filepath::clean(p);
    if let Some(unc) = clean.strip_prefix(r"\\") {
        return format!(r"\\?\UNC\{unc}");
    }
    format!(r"\\?\{clean}")
}

#[cfg(not(windows))]
fn move_file(old: &str, new: &str) -> io::Result<()> {
    // Go refuses to rename onto an existing folder unless it is the same file.
    if let Ok(fi) = fs::symlink_metadata(new)
        && fi.is_dir()
    {
        use std::os::unix::fs::MetadataExt;
        let ofi = fs::symlink_metadata(old)?;
        if old == new || fi.dev() != ofi.dev() || fi.ino() != ofi.ino() {
            return Err(io::Error::from_raw_os_error(17));
        }
    }
    fs::rename(old, new)
}

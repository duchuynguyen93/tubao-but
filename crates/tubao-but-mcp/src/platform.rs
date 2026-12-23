//! What differs between macOS, Windows and Linux (shortcuts and menus aside, which the window
//! has in `keys.rs`).
//!
//! The agent channel is a unix socket on all three: it can only be reached from this machine.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(unix)]
pub use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(windows)]
pub use uds_windows::{UnixListener, UnixStream};

use crate::{DATA_DIR_NAME, HOME_ENV};

/// The system whose folder rules apply. A value, so all three can be tested on any of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Mac,
    Windows,
    Linux,
}

/// The one this build runs on.
pub const OS: Os = if cfg!(target_os = "macos") {
    Os::Mac
} else if cfg!(windows) {
    Os::Windows
} else {
    Os::Linux
};

/// How environment variables are read (`std::env::var_os`, or a test's table).
pub type Env<'a> = &'a dyn Fn(&str) -> Option<OsString>;

fn path_var(env: Env, name: &str) -> Option<PathBuf> {
    env(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn required(env: Env, name: &str) -> Result<PathBuf, String> {
    path_var(env, name).ok_or_else(|| format!("Không tìm được thư mục dữ liệu: thiếu biến môi trường {name}."))
}

/// The app's data folder. Never a guess: without the variable it needs, an error.
pub fn data_dir_for(os: Os, env: Env) -> Result<PathBuf, String> {
    if let Some(dir) = env(HOME_ENV) {
        return Ok(PathBuf::from(dir));
    }
    let base = match os {
        Os::Mac => required(env, "HOME")?.join("Library/Application Support"),
        Os::Windows => required(env, "LOCALAPPDATA")?,
        // The XDG specification says to ignore a relative value.
        Os::Linux => match path_var(env, "XDG_DATA_HOME").filter(|p| p.has_root()) {
            Some(dir) => dir,
            None => required(env, "HOME")?.join(".local/share"),
        },
    };
    Ok(base.join(DATA_DIR_NAME))
}

/// Where a new document is offered to be saved.
pub fn documents_dir_for(os: Os, env: Env) -> Option<PathBuf> {
    match os {
        Os::Mac => Some(path_var(env, "HOME")?.join("Documents")),
        Os::Windows => Some(path_var(env, "USERPROFILE")?.join("Documents")),
        Os::Linux => {
            let home = path_var(env, "HOME")?;
            let config = path_var(env, "XDG_CONFIG_HOME").filter(|p| p.has_root()).unwrap_or_else(|| home.join(".config"));
            let set = std::fs::read_to_string(config.join("user-dirs.dirs")).ok().and_then(|text| xdg_documents(&text, &home));
            let usual = home.join("Documents");
            Some(set.unwrap_or_else(|| if usual.is_dir() { usual } else { home }))
        }
    }
}

/// `XDG_DOCUMENTS_DIR` in the text of a `user-dirs.dirs` file: `"$HOME/..."` or an absolute path.
fn xdg_documents(text: &str, home: &Path) -> Option<PathBuf> {
    // The file is a shell fragment: the last assignment wins.
    let value = text.lines().filter_map(|line| line.trim().strip_prefix("XDG_DOCUMENTS_DIR=")).next_back()?;
    let value = value.trim().strip_prefix('"')?.strip_suffix('"')?;
    match value.strip_prefix("$HOME") {
        Some("") => Some(home.to_path_buf()),
        Some(rest) => {
            let rest = rest.strip_prefix('/')?.trim_end_matches('/');
            Some(if rest.is_empty() { home.to_path_buf() } else { home.join(rest) })
        }
        None => Some(PathBuf::from(value)).filter(|p| p.has_root()),
    }
}

/// [`documents_dir_for`] here and now.
pub fn documents_dir() -> Option<PathBuf> {
    documents_dir_for(OS, &|name| std::env::var_os(name))
}

/// Create `path` (and its parents) for this user only.
///
/// On Windows no ACL is set: the folder is under `%LOCALAPPDATA%` and inherits its access, which is
/// that user, Administrators and SYSTEM.
pub fn private_dir(path: &Path) -> io::Result<()> {
    std::fs::create_dir_all(path)?;
    set_mode(path, 0o700)
}

/// Make the file at `path` this user's only. Nothing to do on Windows (see [`private_dir`]).
pub fn private_file(path: &Path) -> io::Result<()> {
    set_mode(path, 0o600)
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> io::Result<()> {
    Ok(())
}

/// Remove a socket file, if there is one. Don't ask `exists()` first: on Windows a socket is a
/// reparse point, which `exists()` can report as missing.
pub fn remove_socket(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// This process's resident memory in MB; `None` where it isn't measured (Windows).
pub fn rss_mb() -> Option<f64> {
    if !cfg!(unix) {
        return None;
    }
    let out = Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().ok()?;
    String::from_utf8(out.stdout).ok()?.trim().parse::<f64>().ok().map(|kb| kb / 1024.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| vars.iter().find(|(k, _)| *k == name).map(|(_, v)| OsString::from(v))
    }

    #[test]
    fn data_folder_on_each_system() {
        let at = |os, vars: &[(&str, &str)]| data_dir_for(os, &env(vars));
        let home = [("HOME", "/home/u")];
        assert_eq!(at(Os::Mac, &home), Ok(Path::new("/home/u").join("Library/Application Support").join(DATA_DIR_NAME)));
        assert_eq!(at(Os::Linux, &home), Ok(Path::new("/home/u").join(".local/share").join(DATA_DIR_NAME)));
        assert_eq!(at(Os::Windows, &[("LOCALAPPDATA", r"C:\Users\u\AppData\Local")]), Ok(Path::new(r"C:\Users\u\AppData\Local").join(DATA_DIR_NAME)));
        assert_eq!(at(Os::Linux, &[("XDG_DATA_HOME", "/data"), ("HOME", "/home/u")]), Ok(Path::new("/data").join(DATA_DIR_NAME)));
        let relative = [("XDG_DATA_HOME", "data"), ("HOME", "/home/u")];
        assert_eq!(at(Os::Linux, &relative), at(Os::Linux, &home), "a relative XDG_DATA_HOME is ignored");

        for os in [Os::Mac, Os::Windows, Os::Linux] {
            let error = at(os, &[("XDG_DATA_HOME", "data"), ("HOME", "")]).unwrap_err();
            assert!(error.contains("thiếu biến môi trường"), "{os:?}: {error}");
            assert_eq!(at(os, &[(HOME_ENV, "/tmp/x")]), Ok(PathBuf::from("/tmp/x")), "{os:?}");
        }
    }

    #[test]
    fn documents_folder_on_each_system() {
        assert_eq!(documents_dir_for(Os::Mac, &env(&[("HOME", "/Users/u")])), Some(Path::new("/Users/u").join("Documents")));
        assert_eq!(documents_dir_for(Os::Windows, &env(&[("USERPROFILE", r"C:\Users\u")])), Some(Path::new(r"C:\Users\u").join("Documents")));
        for os in [Os::Mac, Os::Windows, Os::Linux] {
            assert_eq!(documents_dir_for(os, &env(&[])), None, "{os:?}");
        }
    }

    #[test]
    fn linux_documents_follows_user_dirs() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let vars = |name: &str| (name == "HOME").then(|| home.as_os_str().to_owned());
        assert_eq!(documents_dir_for(Os::Linux, &vars), Some(home.to_path_buf()), "no Documents folder");
        std::fs::create_dir(home.join("Documents")).unwrap();
        assert_eq!(documents_dir_for(Os::Linux, &vars), Some(home.join("Documents")));
        std::fs::create_dir(home.join(".config")).unwrap();
        std::fs::write(home.join(".config/user-dirs.dirs"), "# written by xdg-user-dirs\nXDG_DOCUMENTS_DIR=\"$HOME/Tài liệu\"\n").unwrap();
        assert_eq!(documents_dir_for(Os::Linux, &vars), Some(home.join("Tài liệu")));
    }

    #[test]
    fn user_dirs_values() {
        let home = Path::new("/home/u");
        let read = |line: &str| xdg_documents(line, home);
        assert_eq!(read("XDG_DOCUMENTS_DIR=\"$HOME/Docs\""), Some(home.join("Docs")));
        assert_eq!(read("XDG_DOCUMENTS_DIR=\"/srv/docs\""), Some(PathBuf::from("/srv/docs")));
        assert_eq!(read("XDG_DOCUMENTS_DIR=\"$HOME/\""), Some(home.to_path_buf()));
        for ignored in ["#XDG_DOCUMENTS_DIR=\"/a\"", "XDG_DOCUMENTS_DIR=\"docs\"", "XDG_DOCUMENTS_DIR=/a", "XDG_DESKTOP_DIR=\"/a\""] {
            assert_eq!(read(ignored), None, "{ignored}");
        }
    }
}

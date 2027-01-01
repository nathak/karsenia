//! What differs between Linux/macOS and Windows, in one place.
use std::path::{Path, PathBuf};

/// The user's home folder: `HOME` where it exists, `USERPROFILE` on Windows.
pub fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE").map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(PathBuf::from)
    }
}

/// The Downloads folder a `user-dirs.dirs` file names (`XDG_DOWNLOAD_DIR="$HOME/..."` or an absolute path in quotes); any other form is `None`.
pub fn xdg_download(text: &str, home: &Path) -> Option<PathBuf> {
    let line = text.lines().map(str::trim).find(|l| l.starts_with("XDG_DOWNLOAD_DIR="))?;
    let value = line.strip_prefix("XDG_DOWNLOAD_DIR=")?.trim().strip_prefix('"')?.strip_suffix('"')?;
    if let Some(rest) = value.strip_prefix("$HOME/") {
        return (!rest.is_empty()).then(|| home.join(rest));
    }
    value.starts_with('/').then(|| PathBuf::from(value))
}

/// A canonical path in the form other programs take. On Windows `canonicalize` answers `\\?\C:\...`; git and the shell want
/// `C:\...`, so the prefix is left out for a plain drive path that fits the usual length (a UNC or longer path keeps it).
pub fn canon(path: &Path) -> std::io::Result<PathBuf> {
    Ok(plain(path.canonicalize()?))
}

/// An already canonical path in the form other programs take (see `canon`); unchanged except on Windows.
pub fn plain(real: PathBuf) -> PathBuf {
    #[cfg(windows)]
    if let Some(s) = real.to_str() {
        let plain = strip_verbatim(s);
        if plain.len() != s.len() {
            return PathBuf::from(plain);
        }
    }
    real
}

/// A path without the `\\?\` that `canonicalize` puts before a plain drive path on Windows (a share or a path of 260 characters or more
/// keeps it). A path that has no such prefix is returned as it is, on every system, so the same text can be compared wherever it came from.
pub fn strip_verbatim(path: &str) -> &str {
    if let Some(rest) = path.strip_prefix(r"\\?\") {
        let bytes = rest.as_bytes();
        if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\' && rest.len() < 260 {
            return rest;
        }
    }
    path
}

/// Whether a candidate for the `claude` program is one this build will run. On Windows only a real executable is run:
/// a `.cmd` or `.bat` file goes through the command interpreter's quoting, and the settings and prompt text passed as
/// arguments must not.
pub fn runnable_claude(path: &Path) -> bool {
    if cfg!(windows) {
        path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    } else {
        true
    }
}

/// The first program called `stem` on `path_var` this build will run (on Windows only an `.exe`, for the reason given at `runnable_claude`).
pub fn find_program(path_var: &std::ffi::OsStr, stem: &str) -> Option<PathBuf> {
    let name = if cfg!(windows) { format!("{stem}.exe") } else { stem.to_owned() };
    std::env::split_paths(path_var).map(|dir| dir.join(&name)).find(|p| p.is_file() && runnable_claude(p))
}

/// The `PATH` for a program opened from Finder (macOS): it starts with the system's short list, not the shell's, so `claude` (and the
/// `node` an npm-installed one runs on) are not found where they usually live. `current` with the places such programs are usually put
/// added after it (only those that exist, and only if they are not there already); a place of the person's own `PATH` still comes first.
pub fn with_usual_program_dirs(current: &std::ffi::OsStr, home: Option<&Path>) -> std::ffi::OsString {
    let mut dirs: Vec<PathBuf> = std::env::split_paths(current).collect();
    let mut usual: Vec<PathBuf> = Vec::new();
    if let Some(home) = home {
        usual.extend([".local/bin", ".claude/local", ".npm-global/bin", ".bun/bin", ".volta/bin"].iter().map(|d| home.join(d)));
    }
    usual.extend(["/opt/homebrew/bin", "/usr/local/bin"].iter().map(PathBuf::from));
    for dir in usual {
        if dir.is_dir() && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    std::env::join_paths(dirs).unwrap_or_else(|_| current.to_owned())
}

/// Windows only: the data folder must sit inside the user's profile, whose default access list names the user, the
/// system and the administrators. No mode bits are set there, so a folder elsewhere would hold whatever its parent says.
pub fn data_dir_in_profile(data: &Path, profile: &Path) -> bool {
    let Ok(profile) = profile.canonicalize() else { return false };
    // The nearest folder that exists is resolved; what lies below it is still to be made and must be plain names (no `..`).
    let mut existing = data;
    loop {
        if let Ok(real) = existing.canonicalize() {
            return real.starts_with(&profile);
        }
        match (existing.file_name(), existing.parent()) {
            (Some(_), Some(parent)) => existing = parent,
            _ => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn xdg_download_dir_is_read_from_the_home_form_or_an_absolute_path_only() {
        let home = Path::new("/home/a");
        assert_eq!(xdg_download("# c\nXDG_DESKTOP_DIR=\"$HOME/Desktop\"\nXDG_DOWNLOAD_DIR=\"$HOME/다운로드\"\n", home), Some(PathBuf::from("/home/a/다운로드")));
        assert_eq!(xdg_download("  XDG_DOWNLOAD_DIR=\"/data/dl\"", home), Some(PathBuf::from("/data/dl")));
        for text in ["", "XDG_DOWNLOAD_DIR=\"$HOME/\"", "XDG_DOWNLOAD_DIR=\"relative\"", "XDG_DOWNLOAD_DIR=/data/dl", "XDG_DOWNLOAD_DIR=\"$HOME", "#XDG_DOWNLOAD_DIR=\"/x\""] {
            assert_eq!(xdg_download(text, home), None, "{text}");
        }
    }

    use super::*;

    #[test]
    fn the_places_claude_usually_lives_are_added_after_the_given_path_and_only_when_they_exist() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join(".local/bin")).unwrap();
        std::fs::create_dir_all(home.path().join(".bun/bin")).unwrap();
        let given = std::env::join_paths(["/usr/bin", "/bin"]).unwrap();
        let got = with_usual_program_dirs(&given, Some(home.path()));
        let dirs: Vec<PathBuf> = std::env::split_paths(&got).collect();
        assert_eq!(&dirs[..2], [PathBuf::from("/usr/bin"), PathBuf::from("/bin")], "what was there stays first");
        assert!(dirs.contains(&home.path().join(".local/bin")) && dirs.contains(&home.path().join(".bun/bin")));
        assert!(!dirs.contains(&home.path().join(".volta/bin")), "a folder that does not exist is not added");
        // Nothing is added twice.
        let again = with_usual_program_dirs(&got, Some(home.path()));
        assert_eq!(std::env::split_paths(&again).count(), dirs.len());
        // No home folder: only the system places.
        assert!(std::env::split_paths(&with_usual_program_dirs(std::ffi::OsStr::new(""), None)).all(|d| d.starts_with("/opt/homebrew") || d.starts_with("/usr/local") || d.as_os_str().is_empty()));
    }

    #[test]
    fn strip_verbatim_only_short_drive_paths() {
        assert_eq!(strip_verbatim(r"\\?\C:\p"), r"C:\p");
        assert_eq!(strip_verbatim(r"\\?\UNC\srv\x"), r"\\?\UNC\srv\x", "a share keeps the prefix");
        let long = format!(r"\\?\C:\{}", "a".repeat(260));
        assert_eq!(strip_verbatim(&long), long, "a path that is too long keeps the prefix");
        assert_eq!(strip_verbatim("/p"), "/p");
        assert_eq!(strip_verbatim(r"C:\p"), r"C:\p");
    }

    #[test]
    fn data_folder_must_be_inside_the_profile() {
        let tmp = tempfile::tempdir().unwrap();
        let profile = tmp.path().join("profile");
        std::fs::create_dir_all(profile.join("data")).unwrap();
        std::fs::create_dir_all(tmp.path().join("elsewhere")).unwrap();
        assert!(data_dir_in_profile(&profile.join("data"), &profile));
        assert!(data_dir_in_profile(&profile.join("not-yet-made"), &profile), "a folder about to be made counts by its parent");
        assert!(data_dir_in_profile(&profile.join(".local").join("share").join("tenrec"), &profile), "so does one several levels down");
        assert!(!data_dir_in_profile(&profile.join("a").join("..").join("..").join("elsewhere"), &profile), "a `..` below a missing folder is refused");
        assert!(!data_dir_in_profile(&tmp.path().join("elsewhere"), &profile));
        assert!(!data_dir_in_profile(&profile.join("data"), &tmp.path().join("missing")));
    }

    #[test]
    fn find_program_takes_the_first_program_on_the_path() {
        let tmp = tempfile::tempdir().unwrap();
        let name = if cfg!(windows) { "claude.exe" } else { "claude" };
        std::fs::create_dir_all(tmp.path().join("a")).unwrap();
        std::fs::create_dir_all(tmp.path().join("b")).unwrap();
        std::fs::write(tmp.path().join("b").join(name), b"").unwrap();
        let path = std::env::join_paths([tmp.path().join("a"), tmp.path().join("b")]).unwrap();
        assert_eq!(find_program(&path, "claude"), Some(tmp.path().join("b").join(name)));
        assert_eq!(find_program(std::ffi::OsStr::new(""), "claude"), None);
    }

    #[test]
    fn only_an_executable_runs_on_windows() {
        assert!(runnable_claude(Path::new("claude.exe")));
        assert_eq!(runnable_claude(Path::new("claude.cmd")), !cfg!(windows));
    }
}

use std::{
    fs::{self, OpenOptions},
    io::Read,
    path::{Component, Path},
};

use e_tui::runtime::terminal::MAX_IMAGE_SOURCE_BYTES;

pub(super) fn load(workspace: &str, target: &str, markdown: bool) -> Option<Vec<u8>> {
    let target = if markdown {
        let path = target.split(['#', '?']).next()?;
        percent_encoding::percent_decode_str(path)
            .decode_utf8()
            .ok()?
    } else {
        target.into()
    };
    if target.is_empty()
        || target.len() > 4096
        || target.chars().any(char::is_control)
        || target.starts_with("//")
        || target.starts_with('\\')
    {
        return None;
    }
    let target = Path::new(target.as_ref());
    let path = if target.is_absolute() {
        target.to_path_buf()
    } else {
        if target.has_root() || matches!(target.components().next(), Some(Component::Prefix(_))) {
            return None;
        }
        Path::new(workspace).join(target)
    };
    if !local_absolute(&path)
        || !path.components().all(|part| match part {
            Component::Normal(name) => ordinary_name(name.to_str().unwrap_or_default()),
            _ => true,
        })
    {
        return None;
    }
    let path = fs::canonicalize(path).ok()?;
    if !local_absolute(&path) || !fs::metadata(&path).ok()?.is_file() {
        return None;
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path).ok()?;
    let info = file.metadata().ok()?;
    if !info.is_file() || info.len() > MAX_IMAGE_SOURCE_BYTES as u64 {
        return None;
    }
    let mut bytes = Vec::with_capacity(info.len() as usize);
    file.take(MAX_IMAGE_SOURCE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= MAX_IMAGE_SOURCE_BYTES).then_some(bytes)
}

fn local_absolute(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::path::Prefix;
        matches!(path.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
    }
    #[cfg(not(windows))]
    {
        !path.as_os_str().to_string_lossy().starts_with("//")
    }
}

fn ordinary_name(name: &str) -> bool {
    if name.is_empty() || name.contains(':') {
        return false;
    }
    #[cfg(windows)]
    {
        if name.ends_with([' ', '.']) || name.contains(['<', '>', '"', '|', '?', '*']) {
            return false;
        }
        let stem = name
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end()
            .to_ascii_uppercase();
        if matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|number| number.chars().count() == 1 && "0123456789¹²³".contains(number))
        {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcript_images_load_ordinary_local_files_outside_workspace() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("workspace");
        fs::create_dir(&workspace).unwrap();
        fs::write(workspace.join("shot #1.png"), b"contained").unwrap();
        let outside = root.path().join("outside.png");
        fs::write(&outside, b"outside").unwrap();
        let scope = workspace.to_str().unwrap();
        assert_eq!(
            load(scope, "shot%20%231.png", true).as_deref(),
            Some(b"contained".as_slice())
        );
        assert_eq!(
            load(scope, "shot #1.png", false).as_deref(),
            Some(b"contained".as_slice())
        );
        assert_eq!(
            load(scope, "%2e%2e/outside.png", true).as_deref(),
            Some(b"outside".as_slice())
        );
        for markdown in [true, false] {
            assert_eq!(
                load(scope, outside.to_str().unwrap(), markdown).as_deref(),
                Some(b"outside".as_slice())
            );
        }
        assert!(load(scope, "%2f%2fnetwork.invalid/image.png", true).is_none());
        assert!(load(scope, "https://example.invalid/image.png", true).is_none());
        assert!(load(scope, scope, false).is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, workspace.join("linked.png")).unwrap();
            assert_eq!(
                load(scope, "linked.png", true).as_deref(),
                Some(b"outside".as_slice())
            );
        }
    }
}

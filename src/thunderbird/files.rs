//! Profile discovery never follows a profile registry outside its installation root.
use super::{BAD, ProfileSource};
use std::fs::{File, Metadata, symlink_metadata};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use zeroize::Zeroizing;

const INI_LIMIT: u64 = 128 * 1024;
const SETTINGS_LIMIT: u64 = 4 * 1024 * 1024;
const LOCAL: &str = "Choose a local Thunderbird profile folder or its prefs.js file without links.";
const READ: &str = "Cannot read this local Thunderbird settings file.";
const MANY: &str = "Too many Thunderbird profiles. Choose one profile folder.";

#[cfg(windows)]
fn local_drive(path: &Path) -> bool {
    use std::path::Prefix;
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    // Reject UNC, devices and drive-relative paths before accessing any file.
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return false;
    };
    let root = [u16::from(letter), 58, 92, 0];
    // SAFETY: NUL-terminated drive root, alive for this synchronous query.
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6)
}

#[cfg(windows)]
fn local(_path: &Path, info: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    // Skip junctions and offline/cloud placeholders that could trigger a download.
    info.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) == 0
}

#[cfg(unix)]
fn local(path: &Path, _info: &Metadata) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(name) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    let mut buffer = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: statfs writes this buffer on success. No fields are read on failure.
    if unsafe { libc::statfs(name.as_ptr(), buffer.as_mut_ptr()) } != 0 {
        return false;
    }
    // SAFETY: the successful call above initialized the output structure.
    let stat = unsafe { buffer.assume_init() };
    #[cfg(target_os = "macos")]
    return stat.f_flags & libc::MNT_LOCAL as u32 != 0;
    #[cfg(target_os = "linux")]
    // Common local filesystems only. Reject NFS, SMB, FUSE, autofs and unknown mounts.
    matches!(
        stat.f_type as u32,
        0xef53
            | 0x9123683e
            | 0x58465342
            | 0x01021994
            | 0x794c7630
            | 0x2fc12fc1
            | 0x52654973
            | 0xf2f52010
            | 0x2011bab0
            | 0x4d44
    )
}

fn check(path: &Path) -> Result<Metadata, String> {
    if !path.is_absolute() || path.as_os_str().as_encoded_bytes().len() > 4096 {
        return Err(LOCAL.into());
    }
    #[cfg(windows)]
    if !local_drive(path) {
        return Err(LOCAL.into());
    }
    let mut current = PathBuf::new();
    for component in path.components() {
        if matches!(component, Component::ParentDir | Component::CurDir) {
            return Err(LOCAL.into());
        }
        #[cfg(windows)]
        if let Component::Normal(name) = component {
            let Some(name) = name.to_str() else {
                return Err(LOCAL.into());
            };
            let stem = name
                .split('.')
                .next()
                .unwrap_or("")
                .trim_end()
                .to_ascii_uppercase();
            if name.contains(':')
                || name.ends_with(['.', ' '])
                || matches!(
                    stem.as_str(),
                    "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
                )
                || (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.chars().count() == 4
            {
                return Err(LOCAL.into());
            }
        }
        current.push(component);
        if matches!(component, Component::Prefix(_)) {
            continue;
        }
        let meta = symlink_metadata(&current).map_err(|_| READ)?;
        if meta.is_symlink() || !local(&current, &meta) {
            return Err(LOCAL.into());
        }
        if current == path {
            return Ok(meta);
        }
        if !meta.is_dir() {
            return Err(LOCAL.into());
        }
    }
    Err(LOCAL.into())
}

fn read(path: &Path, limit: u64) -> Result<Zeroizing<String>, String> {
    let info = check(path)?;
    if !info.is_file() {
        return Err(LOCAL.into());
    }
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let file = options.open(path).map_err(|_| READ)?;
    let opened = file.metadata().map_err(|_| READ)?;
    if !opened.is_file() || !local(path, &opened) {
        return Err(LOCAL.into());
    }
    if opened.len() > limit {
        return Err("This Thunderbird settings file is too large.".into());
    }
    let mut source = Zeroizing::new(String::with_capacity(opened.len() as usize + 1));
    file.take(limit + 1)
        .read_to_string(&mut source)
        .map_err(|_| READ)?;
    if source.len() as u64 > limit {
        return Err("This Thunderbird settings file is too large.".into());
    }
    Ok(source)
}

pub(super) fn settings(path: &Path) -> Result<Zeroizing<String>, String> {
    if check(path)?.is_dir() {
        read(&path.join("prefs.js"), SETTINGS_LIMIT)
    } else if path.file_name().is_some_and(|s| s == "prefs.js") {
        read(path, SETTINGS_LIMIT)
    } else {
        Err(LOCAL.into())
    }
}

fn roots() -> Vec<PathBuf> {
    #[cfg(windows)]
    return std::env::var_os("APPDATA")
        .map(|base| PathBuf::from(base).join("Thunderbird"))
        .into_iter()
        .collect();
    #[cfg(target_os = "macos")]
    return std::env::home_dir()
        .map(|base| base.join("Library/Thunderbird"))
        .into_iter()
        .collect();
    #[cfg(target_os = "linux")]
    std::env::home_dir()
        .into_iter()
        .flat_map(|base| {
            [
                base.join(".thunderbird"),
                base.join("snap/thunderbird/common/.thunderbird"),
                base.join(".var/app/org.mozilla.Thunderbird/.thunderbird"),
            ]
        })
        .collect()
}

pub(crate) fn discover() -> Result<Vec<ProfileSource>, String> {
    let mut profiles = Vec::new();
    for root in roots() {
        if let Ok(ini) = read(&root.join("profiles.ini"), INI_LIMIT) {
            add_profiles(&root, &ini, &mut profiles)?;
        }
    }
    Ok(profiles)
}

pub(super) fn add_profiles(
    root: &Path,
    ini: &str,
    profiles: &mut Vec<ProfileSource>,
) -> Result<(), String> {
    let mut sections = std::collections::BTreeMap::new();
    let mut active = None;
    for line in ini.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if line.starts_with('[') {
            active = None;
            if let Some(id) = line
                .strip_prefix('[')
                .and_then(|line| line.strip_suffix(']'))
                && super::prefs::valid_id(id, "Profile")
            {
                if sections.len() >= 64 {
                    return Err(MANY.into());
                }
                if sections.insert(id, Vec::new()).is_some() {
                    return Err(BAD.into());
                }
                active = sections.get_mut(id);
            }
        } else if let Some(entries) = active.as_mut() {
            entries.push(line);
        }
    }
    for body in sections.into_values() {
        let mut fields = std::collections::BTreeMap::new();
        for line in body {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim();
            if matches!(key, "Path" | "IsRelative" | "Name")
                && fields.insert(key, v.trim()).is_some()
            {
                return Err(BAD.into());
            }
        }
        let Some(value) = fields.get("Path") else {
            continue;
        };
        if value.is_empty()
            || value.starts_with(['/', '\\']) && fields.get("IsRelative") == Some(&"1")
            || value.contains("//")
            || value.contains("\\\\")
            || value.chars().any(char::is_control)
        {
            continue;
        }
        let absolute = Path::new(value);
        let relative = match fields.get("IsRelative") {
            Some(&"1") => absolute,
            Some(&"0") => match absolute.strip_prefix(root) {
                Ok(path) => path,
                Err(_) => continue,
            },
            _ => continue,
        };
        if relative.as_os_str().is_empty()
            || relative
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
            || value.contains(':') && fields.get("IsRelative") == Some(&"1")
            || !cfg!(windows) && value.contains('\\')
        {
            continue;
        }
        let path = root.join(relative);
        if profiles.iter().any(|p| p.path == path)
            || !check(&path).is_ok_and(|m| m.is_dir())
            || !check(&path.join("prefs.js")).is_ok_and(|m| m.is_file())
        {
            continue;
        }
        if profiles.len() >= 64 {
            return Err(MANY.into());
        }
        let mut label = format!("Profile {}", profiles.len() + 1);
        if let Some(name) = fields.get("Name")
            && name.len() <= 64
            && !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || " ._-".contains(c))
        {
            label.push_str(" · ");
            label.push_str(name);
        }
        profiles.push(ProfileSource { label, path });
    }
    Ok(())
}

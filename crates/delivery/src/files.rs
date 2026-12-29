//! Explicitly selected outgoing files. The saved copy has no path to resolve.
use base64::{Engine, display::Base64Display, engine::general_purpose::STANDARD};
use lettre::message::{
    SinglePart,
    header::{ContentDisposition, ContentTransferEncoding, ContentType},
};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use std::{fs::OpenOptions, io::Read, path::Path, sync::Arc};
use zeroize::Zeroizing;

const LIMIT: usize = 8 * 1024 * 1024;
const MAX_FILES: usize = 8;
const SIZE_ERROR: &str = "Attach up to 8 files totaling at most 8 MiB.";
const INVALID: &str = "Choose a regular local file without links and with a safe filename.";

/// A reviewed draft and its send worker share the same immutable byte snapshot.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct OutgoingFile {
    name: String,
    #[serde(serialize_with = "encode")]
    data: Arc<Zeroizing<Vec<u8>>>,
}

fn encode<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(&Base64Display::new(bytes, &STANDARD))
}

impl<'de> Deserialize<'de> for OutgoingFile {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Saved {
            name: String,
            data: String,
        }
        let saved = Saved::deserialize(deserializer)?;
        let data = Zeroizing::new(saved.data);
        if data.len() > LIMIT.div_ceil(3) * 4 {
            return Err(D::Error::custom(SIZE_ERROR));
        }
        let mut bytes = Zeroizing::new(Vec::new());
        STANDARD
            .decode_vec(data.as_bytes(), &mut bytes)
            .map_err(|_| D::Error::custom("Invalid attachment data."))?;
        Self::snapshot(&saved.name, bytes).map_err(D::Error::custom)
    }
}

impl OutgoingFile {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn size(&self) -> usize {
        self.data.len()
    }

    /// Construct a bounded snapshot of bytes the user explicitly supplied.
    pub fn from_bytes(name: &str, data: Vec<u8>) -> Result<Self, String> {
        Self::snapshot(name, Zeroizing::new(data))
    }

    fn snapshot(name: &str, data: Zeroizing<Vec<u8>>) -> Result<Self, String> {
        if !safe_name(name) {
            return Err(INVALID.into());
        }
        if data.len() > LIMIT {
            return Err(SIZE_ERROR.into());
        }
        Ok(Self {
            name: name.into(),
            data: Arc::new(data),
        })
    }

    /// Copy the file selected in the desktop picker. Run on a worker thread.
    pub fn read(path: &Path) -> Result<Self, String> {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| safe_name(n))
            .ok_or(INVALID)?;
        let file = open_file(path).ok_or(INVALID)?;
        let len = file.metadata().map_err(|_| INVALID)?.len();
        if len > LIMIT as u64 {
            return Err(SIZE_ERROR.into());
        }
        let mut bytes = Zeroizing::new(Vec::with_capacity(len as usize));
        file.take(LIMIT as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| INVALID)?;
        if bytes.len() as u64 != len {
            return Err("File size changed. Choose the file again.".into());
        }
        Self::snapshot(name, bytes)
    }

    pub(super) fn part(&self) -> Result<SinglePart, String> {
        let kind = ContentType::parse("application/octet-stream").map_err(|_| INVALID)?;
        Ok(SinglePart::builder()
            .header(kind)
            .header(ContentDisposition::attachment(self.name()))
            .header(ContentTransferEncoding::Base64)
            .body(self.data.to_vec()))
    }
}

pub fn validate_files(files: &[OutgoingFile]) -> Result<(), String> {
    if files.len() > MAX_FILES || files.iter().map(OutgoingFile::size).sum::<usize>() > LIMIT {
        return Err(SIZE_ERROR.into());
    }
    Ok(())
}

fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && !name.starts_with(char::is_whitespace)
        && !name.ends_with(char::is_whitespace)
        && !name.ends_with('.')
        && !name.chars().any(|c| {
            c.is_control()
                || matches!(c,
                    '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*'
                    | '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}' | '\u{feff}'
                )
        })
        && !device(name)
}

fn device(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix).is_some_and(|suffix| {
            suffix.chars().count() == 1
                && suffix.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '¹' | '²' | '³'))
        })
    })
}

fn open_file(path: &Path) -> Option<std::fs::File> {
    if !path.is_absolute()
        || path
            .components()
            .any(|part| part == std::path::Component::ParentDir)
    {
        return None;
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::{
            os::windows::fs::OpenOptionsExt,
            path::{Component, Prefix},
        };
        let mut parts = path.components();
        if !matches!(parts.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
            || parts.next() != Some(Component::RootDir)
            || parts.any(
                |part| !matches!(part, Component::Normal(n) if n.to_str().is_some_and(safe_name)),
            )
        {
            return None;
        }
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(OPEN_REPARSE_POINT);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    for parent in path
        .ancestors()
        .skip(1)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        let m = parent.symlink_metadata().ok()?;
        if !m.is_dir() || linked(&m) {
            return None;
        }
    }
    let before = path.symlink_metadata().ok()?;
    if !before.is_file() || linked(&before) {
        return None;
    }
    let file = options.open(path).ok()?;
    let after = file.metadata().ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (before.dev(), before.ino()) != (after.dev(), after.ino()) {
            return None;
        }
    }
    (after.is_file() && !linked(&after)).then_some(file)
}

fn linked(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    metadata.is_symlink()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn local_folder() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        // macOS may expose the system temp folder through a symlink.
        #[cfg(unix)]
        let path = dir.path().canonicalize().unwrap();
        #[cfg(not(unix))]
        let path = dir.path().to_owned();
        (dir, path)
    }

    #[test]
    fn selected_file_is_a_snapshot_without_a_saved_path() {
        let (_dir, folder) = local_folder();
        let path = folder.join("Färdplan.txt");
        fs::write(&path, b"private sample").unwrap();
        let file = OutgoingFile::read(&path).unwrap();
        fs::write(&path, b"updated on disk").unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(file.name(), "Färdplan.txt");
        assert_eq!(file.size(), 14);
        assert!(Arc::ptr_eq(&file.data, &file.clone().data));
        let snapshot = serde_json::to_string(&file).unwrap();
        assert_eq!(
            snapshot,
            r#"{"name":"Färdplan.txt","data":"cHJpdmF0ZSBzYW1wbGU="}"#
        );
        let loaded: OutgoingFile = serde_json::from_str(&snapshot).unwrap();
        assert!(loaded == file);
        assert_eq!(loaded.data.as_slice(), b"private sample");
    }

    #[test]
    fn invalid_or_path_backed_draft_data_is_rejected() {
        for data in [
            r#"{"name":"draft","data":"%%"}"#,
            r#"{"name":"draft","data":[1,2]}"#,
            r#"{"name":"draft","data":"","path":"local"}"#,
            r#"{"name":"draft","name":"second","data":""}"#,
            r#"{"path":"private.txt"}"#,
            r#"{"name":"../sensitive","data":"YQ=="}"#,
        ] {
            assert!(serde_json::from_str::<OutgoingFile>(data).is_err());
        }
    }

    #[test]
    fn filenames_reject_header_injection_hidden_controls_devices_and_paths() {
        for name in [
            "",
            ".",
            "..",
            ". ",
            " test",
            "name.",
            "filename\t",
            "user/pass",
            "folder\\file",
            "C:file",
            "?:foo",
            "a.txt:stream",
            "user\r\nBcc: other@example.invalid",
            "try\"; name=evil",
            "plain\u{200b}.txt",
            "broken\u{202e}fdp.exe",
            "data\u{2066}x",
            "cOn.cfg",
            "COM1.png",
            "LPT³.txt",
            "aux ",
            "Nul.1",
            "CONOUT$",
            &"x".repeat(256),
        ] {
            assert!(OutgoingFile::from_bytes(name, vec![1]).is_err(), "{name:?}");
            let data = serde_json::json!({"name": name, "data": "YQ=="});
            assert!(serde_json::from_value::<OutgoingFile>(data).is_err());
        }
        for name in [
            "notes 2.txt",
            "åäö.txt",
            "今日.csv",
            "COM21.csv",
            "budget; Q4.txt",
            &"x".repeat(255),
        ] {
            assert!(OutgoingFile::from_bytes(name, vec![]).is_ok(), "{name:?}");
        }
    }

    #[test]
    fn both_bounds_hold_for_the_complete_draft_and_saved_bytes() {
        let empty = OutgoingFile::from_bytes("empty.bin", Vec::new()).unwrap();
        assert!(validate_files(&[]).is_ok());
        assert!(validate_files(&vec![empty.clone(); MAX_FILES]).is_ok());
        assert!(validate_files(&vec![empty; MAX_FILES + 1]).is_err());
        let file = OutgoingFile::from_bytes("limit.bin", vec![42; LIMIT]).unwrap();
        assert!(validate_files(std::slice::from_ref(&file)).is_ok());
        let more = OutgoingFile::from_bytes("one.bin", vec![0]).unwrap();
        assert!(validate_files(&[file.clone(), more]).is_err());
        assert!(OutgoingFile::from_bytes("oversize", vec![0; LIMIT + 1]).is_err());
        let good = serde_json::to_string(&file).unwrap();
        assert!(serde_json::from_str::<OutgoingFile>(&good).unwrap() == file);
        // LIMIT and LIMIT + 1 have the same encoded length here. Check both limits.
        let bad = format!(
            r#"{{"name":"over","data":"{}"}}"#,
            STANDARD.encode(vec![0; LIMIT + 1])
        );
        assert!(serde_json::from_str::<OutgoingFile>(&bad).is_err());
    }

    #[test]
    fn picker_rejects_relative_paths_folders_missing_and_oversized_files() {
        let (_dir, folder) = local_folder();
        assert!(OutgoingFile::read(Path::new("example.txt")).is_err());
        assert!(OutgoingFile::read(&folder).is_err());
        let path = folder.join("sensitive-name.bin");
        let err = OutgoingFile::read(&path).err().unwrap();
        assert!(!err.contains("sensitive-name") && !err.contains(folder.to_str().unwrap()));
        fs::File::create_new(&path)
            .unwrap()
            .set_len((LIMIT + 1) as u64)
            .unwrap();
        assert_eq!(OutgoingFile::read(&path).err().unwrap(), SIZE_ERROR);
    }

    #[cfg(windows)]
    #[test]
    fn windows_rejects_device_network_and_stream_syntax_before_access() {
        for path in [
            r"\\server.invalid\share\report.txt",
            r"\\?\C:\report.txt",
            r"\\.\pipe\mailwiz",
            r"C:\NUL.txt",
            r"C:\COM1\report.txt",
            r"C:\foo.txt:stream",
            r"C:\..\report.txt",
            r"C:report.txt",
        ] {
            assert!(OutgoingFile::read(Path::new(path)).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn unix_rejects_devices_sockets_and_links_through_parents() {
        use std::os::unix::{fs::symlink, net::UnixListener};
        let (_dir, folder) = local_folder();
        let target = folder.join("real");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("one"), b"synthetic").unwrap();
        symlink(&target, folder.join("alias")).unwrap();
        symlink(target.join("one"), folder.join("link")).unwrap();
        let _sock = UnixListener::bind(folder.join("socket")).unwrap();
        for name in ["alias/one", "link", "socket", "/dev/null"] {
            assert!(OutgoingFile::read(&folder.join(name)).is_err());
        }
    }
}

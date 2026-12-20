use std::{
    borrow::Cow,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use gpui_kit::SharedString;
use tempfile::NamedTempFile;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FileContent {
    pub text: SharedString,
    bom: bool,
    crlf: bool,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Document {
    Scratch,
    File(PathBuf),
}

impl Document {
    pub fn name(&self) -> SharedString {
        match self {
            Self::Scratch => "scratch.ts".into(),
            Self::File(path) => path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
                .into(),
        }
    }

    pub fn language(&self) -> &'static str {
        let Self::File(path) = self else {
            return "typescript";
        };

        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default();

        if ["ts", "mts", "cts"]
            .iter()
            .any(|ts| ext.eq_ignore_ascii_case(ts))
        {
            "typescript"
        } else {
            "text"
        }
    }

    pub fn read(&self) -> io::Result<FileContent> {
        match self {
            Self::Scratch => Ok(FileContent::scratch()),
            Self::File(path) => decode(fs::read(path)?),
        }
    }
}

impl FileContent {
    pub fn scratch() -> Self {
        Self {
            text: include_str!("scratch.ts")
                .trim_end()
                .replace("\r\n", "\n")
                .into(),
            bom: false,
            crlf: cfg!(windows),
        }
    }

    pub fn save(&self, path: &Path, text: String, save_as: bool) -> io::Result<Self> {
        if text.contains('\0') {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "Binary content"));
        }

        let mut file = NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
        if self.bom {
            file.write_all("\u{feff}".as_bytes())?;
        }

        let normalized = normalize(&text);

        if self.crlf && normalized.contains('\n') {
            file.write_all(normalized.replace('\n', "\r\n").as_bytes())?;
        } else {
            file.write_all(normalized.as_bytes())?;
        }

        file.as_file().sync_all()?;

        /* A draft may have been in memory while another editor changed the file. */
        if !save_as {
            let disk = decode(fs::read(path)?)?;

            if disk.bom != self.bom
                || (disk.text.contains('\n') && disk.crlf != self.crlf)
                || disk.text.as_str() != normalize(&self.text)
            {
                return Err(io::Error::other("File changed on disk. Save cancelled."));
            }
        }

        if path.try_exists()? {
            let permissions = fs::metadata(path)?.permissions();

            if permissions.readonly() {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Read-only file",
                ));
            }

            file.as_file().set_permissions(permissions)?;
        }

        file.persist(path)?;

        Ok(Self {
            text: text.into(),
            ..self.clone()
        })
    }
}

fn normalize(text: &str) -> Cow<'_, str> {
    if text.contains("\r\n") {
        Cow::Owned(text.replace("\r\n", "\n"))
    } else {
        Cow::Borrowed(text)
    }
}

fn decode(bytes: Vec<u8>) -> io::Result<FileContent> {
    if bytes.contains(&0) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Binary file"));
    }

    let text = String::from_utf8(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Expected UTF-8 text"))?;

    let bom = text.starts_with('\u{feff}');
    let crlf = text.contains("\r\n");
    let text = if bom || crlf {
        text.strip_prefix('\u{feff}')
            .unwrap_or(&text)
            .replace("\r\n", "\n")
    } else {
        text
    };

    Ok(FileContent {
        text: text.into(),
        bom,
        crlf,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_saves_keep_windows_line_endings_after_removing_all_breaks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.ts");
        let doc = Document::File(path.clone());
        fs::write(&path, "a\r\nb").unwrap();

        let saved = doc.read().unwrap().save(&path, "ab".into(), false).unwrap();
        let saved = saved.save(&path, "ab\r\nc".into(), false).unwrap();
        saved.save(&path, "ab\nc\n".into(), false).unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), "ab\r\nc\r\n");
    }

    #[test]
    fn reads_windows_text_without_changing_the_final_newline() {
        let text = decode("\u{feff}привет\r\nмир\r\n".as_bytes().to_vec()).unwrap();
        assert_eq!(text.text.as_str(), "привет\nмир\n");
        assert!(decode(Vec::new()).unwrap().text.is_empty());
    }

    #[test]
    fn saves_edits_with_original_encoding_and_line_endings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.ts");
        let doc = Document::File(path.clone());

        for (original, edited, expected) in [
            ("\u{feff}a\r\nb", "я\nb\n", "\u{feff}я\r\nb\r\n"),
            ("a\nb\n", "a\n😀", "a\n😀"),
            ("a", "", ""),
        ] {
            fs::write(&path, original).unwrap();
            let saved = doc
                .read()
                .unwrap()
                .save(&path, edited.into(), false)
                .unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), expected);
            assert_eq!(saved.text.as_str(), edited);
        }
    }

    #[test]
    fn save_as_creates_a_file_and_subsequent_saves_protect_external_edits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scratch.ts");
        let saved = FileContent::scratch()
            .save(&path, "first".into(), true)
            .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "first");

        fs::write(&path, "external").unwrap();
        assert!(saved.save(&path, "second".into(), false).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "external");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn rejects_binary_and_invalid_utf8() {
        assert!(decode(vec![0, 1]).is_err());
        assert!(decode(vec![0xff]).is_err());
    }
}

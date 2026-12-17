use std::{fs, io, path::PathBuf};

use gpui_kit::SharedString;

pub const SCRATCH_TEXT: &str = include_str!("scratch.ts");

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

    pub fn read(&self) -> io::Result<SharedString> {
        match self {
            Self::Scratch => Ok(SCRATCH_TEXT.trim_end().into()),
            Self::File(path) => decode(fs::read(path)?),
        }
    }
}

fn decode(bytes: Vec<u8>) -> io::Result<SharedString> {
    if bytes.contains(&0) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Binary file"));
    }

    let text = String::from_utf8(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Expected UTF-8 text"))?;
    if !text.starts_with('\u{feff}') && !text.contains("\r\n") {
        return Ok(text.into());
    }

    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    Ok(text.replace("\r\n", "\n").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_windows_text_without_changing_the_final_newline() {
        let text = decode("\u{feff}привет\r\nмир\r\n".as_bytes().to_vec()).unwrap();
        assert_eq!(text.as_str(), "привет\nмир\n");
        assert!(decode(Vec::new()).unwrap().is_empty());
    }

    #[test]
    fn rejects_binary_and_invalid_utf8() {
        assert!(decode(vec![0, 1]).is_err());
        assert!(decode(vec![0xff]).is_err());
    }
}

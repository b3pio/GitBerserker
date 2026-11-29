//! Text encodings for files that are not UTF-8: decoding diffs, blame and file views, and saving from the editor.

use crate::error::{Error, Result};
use encoding_rs::{Encoding, UTF_16BE, UTF_16LE, UTF_8};

/// How bytes become text. `Guess` settles on one encoding per file (BOM, then UTF-8, then a statistical guess).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TextEncoding {
    #[default]
    Utf8,
    Guess,
    Named(&'static Encoding),
}

impl TextEncoding {
    /// A WHATWG label such as `windows-1252`, or `utf-8` / `guess`. Unknown labels fall back to UTF-8.
    pub fn from_label(label: &str) -> TextEncoding {
        match label.trim().to_ascii_lowercase().as_str() {
            "" | "utf-8" | "utf8" => TextEncoding::Utf8,
            "guess" => TextEncoding::Guess,
            l => match Encoding::for_label(l.as_bytes()) {
                Some(e) if e == UTF_8 => TextEncoding::Utf8,
                Some(e) => TextEncoding::Named(e),
                None => TextEncoding::Utf8,
            },
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            TextEncoding::Utf8 => "UTF-8",
            TextEncoding::Guess => "guess",
            TextEncoding::Named(e) => e.name(),
        }
    }

    /// Decides a guess from the content; other choices stay as they are.
    pub fn settle(self, content: &[u8]) -> TextEncoding {
        if self != TextEncoding::Guess {
            return self;
        }
        if let Some((e, _)) = Encoding::for_bom(content) {
            return if e == UTF_8 { TextEncoding::Utf8 } else { TextEncoding::Named(e) };
        }
        if std::str::from_utf8(content).is_ok() {
            return TextEncoding::Utf8;
        }
        let mut det = chardetng::EncodingDetector::new();
        det.feed(content, true);
        match det.guess(None, true) {
            e if e == UTF_8 => TextEncoding::Utf8,
            e => TextEncoding::Named(e),
        }
    }

    /// Bytes without a BOM to text; malformed sequences become U+FFFD.
    pub fn decode(self, bytes: &[u8]) -> String {
        match self {
            TextEncoding::Named(e) => e.decode_without_bom_handling(bytes).0.into_owned(),
            _ => String::from_utf8_lossy(bytes).into_owned(),
        }
    }

    /// Text to bytes, without a BOM. Fails rather than write characters the encoding cannot hold.
    pub fn encode(self, text: &str) -> Result<Vec<u8>> {
        match self {
            TextEncoding::Named(e) if e == UTF_16LE => Ok(text.encode_utf16().flat_map(u16::to_le_bytes).collect()),
            TextEncoding::Named(e) if e == UTF_16BE => Ok(text.encode_utf16().flat_map(u16::to_be_bytes).collect()),
            TextEncoding::Named(e) => {
                let (bytes, _, unmappable) = e.encode(text);
                if unmappable {
                    let bad: String = text.chars().filter(|c| e.encode(&c.to_string()).2).take(5).collect();
                    return Err(Error::msg(format!("{} cannot store some characters ({bad}); choose another encoding under Repository settings", e.name())));
                }
                Ok(bytes.into_owned())
            }
            _ => Ok(text.as_bytes().to_vec()),
        }
    }

    pub fn is_utf16(self) -> bool {
        matches!(self, TextEncoding::Named(e) if e == UTF_16LE || e == UTF_16BE)
    }
}

/// The byte-order mark of a file and the encoding it announces.
pub fn bom(content: &[u8]) -> Option<(TextEncoding, usize)> {
    Encoding::for_bom(content).map(|(e, len)| (if e == UTF_8 { TextEncoding::Utf8 } else { TextEncoding::Named(e) }, len))
}

pub fn bom_bytes(enc: TextEncoding) -> &'static [u8] {
    match enc {
        TextEncoding::Named(e) if e == UTF_16LE => b"\xff\xfe",
        TextEncoding::Named(e) if e == UTF_16BE => b"\xfe\xff",
        _ => b"\xef\xbb\xbf",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_decode_encode_and_guess() {
        let cp = TextEncoding::from_label("Windows-1252");
        assert_eq!(cp.name(), "windows-1252");
        assert_eq!(TextEncoding::from_label("latin1"), cp, "WHATWG maps latin1 to windows-1252");
        assert_eq!(TextEncoding::from_label("nonsense"), TextEncoding::Utf8);
        assert_eq!(cp.decode(b"caf\xe9"), "café");
        assert_eq!(cp.encode("café").unwrap(), b"caf\xe9");
        assert!(cp.encode("ok \u{4e2d}").unwrap_err().to_string().contains("cannot store"));
        assert_eq!(TextEncoding::Guess.settle("plain ascii and é".as_bytes()), TextEncoding::Utf8);
        let latin = b"Le caf\xe9 est tr\xe8s bon, et la cr\xe8me br\xfbl\xe9e aussi. \xc0 bient\xf4t, ch\xe8re amie.";
        assert_eq!(TextEncoding::Guess.settle(latin).name(), "windows-1252");
        let le = TextEncoding::Named(UTF_16LE);
        assert_eq!(le.encode("hi").unwrap(), b"h\0i\0");
        assert_eq!(bom(b"\xff\xfeh\0").map(|(e, n)| (e.name(), n)), Some(("UTF-16LE", 2)));
        assert_eq!(bom(b"\xef\xbb\xbfx").map(|(e, n)| (e.name(), n)), Some(("UTF-8", 3)));
        assert!(bom(b"x").is_none());
    }
}

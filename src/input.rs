//! Reading CSV text: encoding detection (UTF-8, UTF-8 with BOM, Windows-1254) and delimiter sniffing.

use anyhow::{Context, Result};
use encoding_rs::WINDOWS_1254;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    /// Legacy Turkish Windows code page; Excel in Turkish locale still saves CSV like this.
    Windows1254,
}

impl std::fmt::Display for Encoding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Encoding::Utf8 => "UTF-8",
            Encoding::Utf8Bom => "UTF-8 (BOM)",
            Encoding::Windows1254 => "Windows-1254",
        })
    }
}

/// Decodes bytes to text. Valid UTF-8 is taken as-is; anything else is read as Windows-1254,
/// which also covers plain ASCII and Latin-1 style files.
pub fn decode(bytes: &[u8]) -> (String, Encoding) {
    if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        return (
            String::from_utf8_lossy(rest).into_owned(),
            Encoding::Utf8Bom,
        );
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => (s.to_owned(), Encoding::Utf8),
        Err(_) => {
            let (text, _, _) = WINDOWS_1254.decode(bytes);
            (text.into_owned(), Encoding::Windows1254)
        }
    }
}

pub fn read(path: &Path) -> Result<(String, Encoding)> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    Ok(decode(&bytes))
}

/// Picks the delimiter that splits the first lines into the same, largest number of fields.
/// Quoted sections are skipped so commas inside "a, b" do not count.
pub fn sniff_delimiter(text: &str) -> u8 {
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(20)
        .collect();
    let mut best = (b',', 0usize, 0usize); // (delimiter, consistent lines, fields)
    for &d in b",;\t|" {
        let counts: Vec<usize> = lines.iter().map(|l| count_outside_quotes(l, d)).collect();
        let Some(&first) = counts.first() else {
            continue;
        };
        if first == 0 {
            continue;
        }
        let consistent = counts.iter().filter(|&&c| c == first).count();
        if (consistent, first) > (best.1, best.2) {
            best = (d, consistent, first);
        }
    }
    best.0
}

fn count_outside_quotes(line: &str, d: u8) -> usize {
    let mut in_quotes = false;
    let mut n = 0;
    for b in line.bytes() {
        if b == b'"' {
            in_quotes = !in_quotes;
        } else if b == d && !in_quotes {
            n += 1;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_encodings() {
        assert_eq!(
            decode("şeker".as_bytes()),
            ("şeker".to_string(), Encoding::Utf8)
        );
        assert_eq!(decode(b"\xEF\xBB\xBFad").1, Encoding::Utf8Bom);
        // "Çağlar" in Windows-1254
        let (text, enc) = decode(&[0xC7, b'a', 0xF0, b'l', b'a', b'r']);
        assert_eq!((text.as_str(), enc), ("Çağlar", Encoding::Windows1254));
    }

    #[test]
    fn sniffs_delimiters() {
        assert_eq!(sniff_delimiter("a;b;c\n1;2,5;3\n"), b';');
        assert_eq!(sniff_delimiter("a,b\n\"x, y\",2\n"), b',');
        assert_eq!(sniff_delimiter("a\tb\tc\n1\t2\t3\n"), b'\t');
        assert_eq!(sniff_delimiter("single\nvalue\n"), b',');
    }
}

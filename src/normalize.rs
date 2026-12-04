//! Value-level fixes. Each function returns `Some(new)` only when it is confident; otherwise the value is kept.

/// Tokens people and tools use for "no value".
pub fn is_null_token(v: &str) -> bool {
    matches!(
        v.trim().to_lowercase().as_str(),
        "" | "null" | "nil" | "none" | "nan" | "n/a" | "na" | "#n/a" | "-" | "—" | "?" | "yok"
    )
}

/// Turkish/European number "1.234,56" → "1234.56". Leaves already-dotted decimals and non-numbers alone.
pub fn decimal_comma(v: &str) -> Option<String> {
    let s = v.trim();
    let (sign, body) = s.strip_prefix('-').map_or(("", s), |b| ("-", b));
    if body.is_empty()
        || !body.contains(',')
        || !body
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == ',')
    {
        return None;
    }
    let (int, frac) = body.rsplit_once(',')?;
    if frac.is_empty() || frac.contains('.') || int.contains(',') {
        return None;
    }
    // Dots in the integer part must be thousands separators: 1.234.567
    let groups: Vec<&str> = int.split('.').collect();
    let grouped_ok =
        groups.len() == 1 || (groups[0].len() <= 3 && groups[1..].iter().all(|g| g.len() == 3));
    if int.is_empty() || !grouped_ok || !groups[0].chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(format!("{sign}{}.{frac}", int.replace('.', "")))
}

fn is_leap(y: u32) -> bool {
    (y.is_multiple_of(4) && !y.is_multiple_of(100)) || y.is_multiple_of(400)
}

fn days_in(y: u32, m: u32) -> u32 {
    match m {
        2 if is_leap(y) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Dates written day-first (31.12.2024, 31/12/2024, 1-2-2024) or already ISO → "2024-12-31".
/// Invalid dates (31.02.2024) are left untouched rather than guessed.
pub fn iso_date(v: &str) -> Option<String> {
    let s = v.trim();
    let parts: Vec<&str> = s.split(['.', '/', '-']).collect();
    if parts.len() != 3
        || !parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 4 && p.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let n: Vec<u32> = parts.iter().map(|p| p.parse().unwrap_or(0)).collect();
    let (y, m, d) = if parts[0].len() == 4 {
        (n[0], n[1], n[2])
    } else if parts[2].len() == 4 {
        (n[2], n[1], n[0])
    } else {
        return None;
    };
    if !(1..=12).contains(&m) || d == 0 || d > days_in(y, m) || !(1000..=9999).contains(&y) {
        return None;
    }
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

/// Turkish phone numbers to E.164: "0532 123 45 67", "(532) 123-4567", "+90 532 1234567" → "+905321234567".
pub fn tr_phone(v: &str) -> Option<String> {
    let digits: String = v.chars().filter(|c| c.is_ascii_digit()).collect();
    if v.chars().any(|c| c.is_alphabetic()) {
        return None;
    }
    let national = match digits.len() {
        10 => digits.as_str(),
        11 if digits.starts_with('0') => &digits[1..],
        12 if digits.starts_with("90") => &digits[2..],
        _ => return None,
    };
    // Turkish numbers start with 2–5 (landlines 2xx–4xx, mobiles 5xx) or 8 (850 etc.).
    matches!(national.as_bytes()[0], b'2'..=b'5' | b'8').then(|| format!("+90{national}"))
}

pub fn email(v: &str) -> Option<String> {
    let s = v.trim();
    (s.contains('@') && !s.contains(' ')).then(|| s.to_lowercase())
}

/// Collapses runs of whitespace (including non-breaking spaces from Excel) and trims.
pub fn tidy_spaces(v: &str) -> String {
    v.split(|c: char| c.is_whitespace() || c == '\u{a0}')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nulls() {
        for v in ["", " NULL ", "N/A", "-", "nan", "Yok"] {
            assert!(is_null_token(v), "{v}");
        }
        assert!(!is_null_token("0"));
    }

    #[test]
    fn decimals() {
        assert_eq!(decimal_comma("1.234,56").as_deref(), Some("1234.56"));
        assert_eq!(decimal_comma("-12,5").as_deref(), Some("-12.5"));
        assert_eq!(decimal_comma("1.234.567,8").as_deref(), Some("1234567.8"));
        for keep in ["1234.56", "12", "1,234,567", "12.34,5", "abc,1", "1,"] {
            assert_eq!(decimal_comma(keep), None, "{keep}");
        }
    }

    #[test]
    fn dates() {
        assert_eq!(iso_date("31.12.2024").as_deref(), Some("2024-12-31"));
        assert_eq!(iso_date("1/2/2024").as_deref(), Some("2024-02-01"));
        assert_eq!(iso_date("2024-2-29").as_deref(), Some("2024-02-29"));
        assert_eq!(iso_date("29.02.2023"), None);
        assert_eq!(iso_date("12.31.2024"), None); // month-first is not guessed
        assert_eq!(iso_date("31.12.24"), None);
    }

    #[test]
    fn phones() {
        for v in [
            "0532 123 45 67",
            "(532) 123-4567",
            "+90 532 1234567",
            "905321234567",
        ] {
            assert_eq!(tr_phone(v).as_deref(), Some("+905321234567"), "{v}");
        }
        assert_eq!(tr_phone("0216 555 11 22").as_deref(), Some("+902165551122"));
        assert_eq!(tr_phone("123"), None);
        assert_eq!(tr_phone("0532 abc"), None);
        assert_eq!(tr_phone("0712 345 67 89"), None);
    }

    #[test]
    fn misc() {
        assert_eq!(
            email("  Ayse@Example.COM ").as_deref(),
            Some("ayse@example.com")
        );
        assert_eq!(email("not an email"), None);
        assert_eq!(tidy_spaces("  a \u{a0}\t b  "), "a b");
    }
}

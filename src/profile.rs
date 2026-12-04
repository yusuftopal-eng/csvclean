//! Column profiling: inferred type, fill rate, distinct values, range and most common values.

use crate::normalize;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Serialize, PartialEq, Eq, Hash, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Empty,
    Integer,
    Decimal,
    Date,
    Boolean,
    Email,
    Phone,
    Text,
}

#[derive(Debug, Serialize)]
pub struct ColumnProfile {
    pub name: String,
    pub kind: Kind,
    pub filled: usize,
    pub empty: usize,
    pub distinct: usize,
    pub min: Option<String>,
    pub max: Option<String>,
    pub top: Vec<(String, usize)>,
    /// Values that do not match the inferred type, e.g. "abc" in a number column.
    pub outliers: usize,
}

fn kind_of(v: &str) -> Kind {
    let t = v.trim();
    if t.is_empty() || normalize::is_null_token(t) {
        Kind::Empty
    } else if t.parse::<i64>().is_ok() {
        Kind::Integer
    } else if t.parse::<f64>().is_ok() || normalize::decimal_comma(t).is_some() {
        Kind::Decimal
    } else if normalize::iso_date(t).is_some() {
        Kind::Date
    } else if matches!(
        t.to_lowercase().as_str(),
        "true" | "false" | "evet" | "hayır" | "yes" | "no"
    ) {
        Kind::Boolean
    } else if normalize::email(t).is_some() {
        Kind::Email
    } else if normalize::tr_phone(t).is_some() {
        Kind::Phone
    } else {
        Kind::Text
    }
}

fn as_number(v: &str) -> Option<f64> {
    v.trim()
        .parse::<f64>()
        .ok()
        .or_else(|| normalize::decimal_comma(v)?.parse().ok())
}

pub fn profile(headers: &[String], rows: &[Vec<String>]) -> Vec<ColumnProfile> {
    headers
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let values: Vec<&str> = rows
                .iter()
                .map(|r| r.get(i).map_or("", String::as_str))
                .collect();
            let mut kinds: HashMap<Kind, usize> = HashMap::new();
            let mut counts: HashMap<&str, usize> = HashMap::new();
            for v in &values {
                *kinds.entry(kind_of(v)).or_default() += 1;
                if !normalize::is_null_token(v) {
                    *counts.entry(v.trim()).or_default() += 1;
                }
            }
            let empty = kinds.get(&Kind::Empty).copied().unwrap_or(0);
            let filled = values.len() - empty;
            // The dominant non-empty kind. Integers and decimals count together as "numeric";
            // on a tie the more specific kind wins over plain text.
            let count = |k: Kind| kinds.get(&k).copied().unwrap_or(0);
            let numeric = count(Kind::Integer) + count(Kind::Decimal);
            let numeric_kind = if count(Kind::Decimal) > 0 {
                Kind::Decimal
            } else {
                Kind::Integer
            };
            let candidates = [
                (numeric_kind, numeric),
                (Kind::Date, count(Kind::Date)),
                (Kind::Boolean, count(Kind::Boolean)),
                (Kind::Email, count(Kind::Email)),
                (Kind::Phone, count(Kind::Phone)),
                (Kind::Text, count(Kind::Text)),
            ];
            let kind = candidates
                .iter()
                .filter(|(_, n)| *n > 0)
                .fold(None::<(Kind, usize)>, |best, &(k, n)| match best {
                    Some((_, bn)) if bn >= n => best,
                    _ => Some((k, n)),
                })
                .map_or(Kind::Empty, |(k, _)| k);
            let matching = |k: Kind| kind == k || (kind == Kind::Decimal && k == Kind::Integer);
            let outliers = kinds
                .iter()
                .filter(|(k, _)| **k != Kind::Empty && !matching(**k))
                .map(|(_, n)| n)
                .sum();

            let (min, max) = match kind {
                Kind::Integer | Kind::Decimal => {
                    let nums: Vec<f64> = values.iter().filter_map(|v| as_number(v)).collect();
                    let lo = nums.iter().copied().fold(f64::INFINITY, f64::min);
                    let hi = nums.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    if nums.is_empty() {
                        (None, None)
                    } else {
                        (Some(fmt_num(lo)), Some(fmt_num(hi)))
                    }
                }
                Kind::Date => {
                    let mut dates: Vec<String> = values
                        .iter()
                        .filter_map(|v| normalize::iso_date(v))
                        .collect();
                    dates.sort();
                    (dates.first().cloned(), dates.last().cloned())
                }
                _ => (None, None),
            };
            let mut top: Vec<(String, usize)> =
                counts.iter().map(|(k, v)| (k.to_string(), *v)).collect();
            top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            let distinct = top.len();
            top.truncate(3);
            ColumnProfile {
                name: name.clone(),
                kind,
                filled,
                empty,
                distinct,
                min,
                max,
                top,
                outliers,
            }
        })
        .collect()
}

fn fmt_num(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{v:.0}")
    } else {
        format!("{v}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infers_types_and_stats() {
        let h: Vec<String> = ["id", "tutar", "tarih", "eposta", "not"]
            .map(String::from)
            .to_vec();
        let rows: Vec<Vec<String>> = [
            ["1", "10,5", "01.02.2024", "a@b.com", "x"],
            ["2", "3", "2023-12-31", "c@d.com", "NULL"],
            ["3", "abc", "15/06/2024", "", "x"],
        ]
        .iter()
        .map(|r| r.iter().map(|s| s.to_string()).collect())
        .collect();
        let p = profile(&h, &rows);
        assert_eq!(p[0].kind, Kind::Integer);
        assert_eq!(
            (p[0].min.as_deref(), p[0].max.as_deref()),
            (Some("1"), Some("3"))
        );
        assert_eq!(p[1].kind, Kind::Decimal);
        assert_eq!(p[1].outliers, 1);
        assert_eq!(
            (p[1].min.as_deref(), p[1].max.as_deref()),
            (Some("3"), Some("10.5"))
        );
        assert_eq!(p[2].kind, Kind::Date);
        assert_eq!(
            (p[2].min.as_deref(), p[2].max.as_deref()),
            (Some("2023-12-31"), Some("2024-06-15"))
        );
        assert_eq!((p[3].kind, p[3].empty), (Kind::Email, 1));
        assert_eq!((p[4].kind, p[4].filled, p[4].distinct), (Kind::Text, 2, 1));
        assert_eq!(p[4].top, vec![("x".to_string(), 2)]);
    }
}

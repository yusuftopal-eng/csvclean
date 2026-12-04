//! Row and column level cleaning, producing cleaned records plus a report of every change.

use crate::normalize;
use serde::Serialize;
use std::collections::HashSet;

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub decimal_comma: bool,
    pub dates: bool,
    pub phones: bool,
    pub emails: bool,
    pub dedupe: bool,
    /// Column names that identify a row for de-duplication; empty means the whole row.
    pub keys: Vec<String>,
    pub drop_empty_columns: bool,
}

#[derive(Debug, Default, Serialize, PartialEq)]
pub struct Report {
    pub rows_in: usize,
    pub rows_out: usize,
    pub empty_rows_removed: usize,
    pub duplicates_removed: usize,
    pub rows_padded: usize,
    pub rows_truncated: usize,
    pub cells_trimmed: usize,
    pub nulls_normalized: usize,
    pub numbers_fixed: usize,
    pub dates_fixed: usize,
    pub phones_fixed: usize,
    pub emails_fixed: usize,
    pub headers_renamed: usize,
    pub columns_dropped: Vec<String>,
}

fn header_matches(h: &str, needles: &[&str]) -> bool {
    let h = h.to_lowercase();
    needles.iter().any(|n| h.contains(n))
}

/// Header names: tidy spaces, fill blanks ("column_3") and make duplicates unique ("ad", "ad_2").
fn clean_headers(raw: &[String], report: &mut Report) -> Vec<String> {
    let mut seen = HashSet::new();
    raw.iter()
        .enumerate()
        .map(|(i, h)| {
            let base = normalize::tidy_spaces(h);
            let base = if base.is_empty() {
                format!("column_{}", i + 1)
            } else {
                base
            };
            let mut name = base.clone();
            let mut n = 2;
            while !seen.insert(name.to_lowercase()) {
                name = format!("{base}_{n}");
                n += 1;
            }
            if name != *h {
                report.headers_renamed += 1;
            }
            name
        })
        .collect()
}

pub fn clean(
    headers: &[String],
    rows: Vec<Vec<String>>,
    opts: &Options,
) -> anyhow::Result<(Vec<String>, Vec<Vec<String>>, Report)> {
    let mut report = Report {
        rows_in: rows.len(),
        ..Default::default()
    };
    let mut headers = clean_headers(headers, &mut report);
    let width = headers.len();

    let phone_cols: Vec<bool> = headers
        .iter()
        .map(|h| opts.phones && header_matches(h, &["tel", "phone", "gsm", "cep"]))
        .collect();
    let email_cols: Vec<bool> = headers
        .iter()
        .map(|h| opts.emails && header_matches(h, &["mail", "posta"]))
        .collect();
    let key_idx: Vec<usize> = opts
        .keys
        .iter()
        .map(|k| {
            headers
                .iter()
                .position(|h| h.eq_ignore_ascii_case(k.trim()))
                .ok_or_else(|| {
                    anyhow::anyhow!(
                        "key column '{k}' not found; columns are: {}",
                        headers.join(", ")
                    )
                })
        })
        .collect::<anyhow::Result<_>>()?;

    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(rows.len());
    for mut row in rows {
        if row.len() < width {
            row.resize(width, String::new());
            report.rows_padded += 1;
        } else if row.len() > width {
            // Extra cells are only dropped if empty; otherwise keep the data visible in the last column.
            let extra: Vec<String> = row.split_off(width);
            if extra.iter().any(|c| !c.trim().is_empty()) {
                let last = row.last_mut().expect("width > 0");
                for e in extra.iter().filter(|c| !c.trim().is_empty()) {
                    last.push_str(" | ");
                    last.push_str(e.trim());
                }
            }
            report.rows_truncated += 1;
        }

        for (i, cell) in row.iter_mut().enumerate() {
            let tidy = normalize::tidy_spaces(cell);
            if tidy != *cell {
                report.cells_trimmed += 1;
            }
            *cell = tidy;
            if !cell.is_empty() && normalize::is_null_token(cell) {
                *cell = String::new();
                report.nulls_normalized += 1;
                continue;
            }
            if cell.is_empty() {
                continue;
            }
            let fixed = if phone_cols[i] {
                normalize::tr_phone(cell).map(|v| (v, &mut report.phones_fixed))
            } else if email_cols[i] {
                normalize::email(cell).map(|v| (v, &mut report.emails_fixed))
            } else if let Some(d) = opts.dates.then(|| normalize::iso_date(cell)).flatten() {
                Some((d, &mut report.dates_fixed))
            } else {
                opts.decimal_comma
                    .then(|| normalize::decimal_comma(cell))
                    .flatten()
                    .map(|v| (v, &mut report.numbers_fixed))
            };
            if let Some((v, counter)) = fixed
                && v != *cell
            {
                *counter += 1;
                *cell = v;
            }
        }

        if row.iter().all(String::is_empty) {
            report.empty_rows_removed += 1;
            continue;
        }
        if opts.dedupe {
            let key: Vec<String> = if key_idx.is_empty() {
                row.iter().map(|c| c.to_lowercase()).collect()
            } else {
                key_idx.iter().map(|&i| row[i].to_lowercase()).collect()
            };
            if !seen.insert(key) {
                report.duplicates_removed += 1;
                continue;
            }
        }
        out.push(row);
    }

    if opts.drop_empty_columns {
        let keep: Vec<bool> = (0..width)
            .map(|i| out.iter().any(|r| !r[i].is_empty()))
            .collect();
        report.columns_dropped = headers
            .iter()
            .zip(&keep)
            .filter(|(_, k)| !**k)
            .map(|(h, _)| h.clone())
            .collect();
        if !report.columns_dropped.is_empty() {
            headers = headers
                .into_iter()
                .zip(&keep)
                .filter(|(_, k)| **k)
                .map(|(h, _)| h)
                .collect();
            for r in &mut out {
                *r = std::mem::take(r)
                    .into_iter()
                    .zip(&keep)
                    .filter(|(_, k)| **k)
                    .map(|(c, _)| c)
                    .collect();
            }
        }
    }

    report.rows_out = out.len();
    Ok((headers, out, report))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn cleans_rows() {
        let headers = s(&["Ad ", "E-posta", "Telefon", "Tutar", "Tarih", "", "Ad"]);
        let rows = vec![
            s(&[
                "  Ayşe   Yılmaz",
                "AYSE@Mail.com",
                "0532 123 45 67",
                "1.250,50",
                "05.03.2024",
                "",
                "x",
            ]),
            s(&[
                "Ayşe Yılmaz",
                "ayse@mail.com",
                "+90 532 1234567",
                "1250,50",
                "2024-03-05",
                "",
                "x",
            ]),
            s(&["", "NULL", "-", "", ""]),
            s(&[
                "Can",
                "can@x.com",
                "0216 555 11 22",
                "12",
                "31.02.2024",
                "",
                "y",
                "extra",
            ]),
        ];
        let opts = Options {
            decimal_comma: true,
            dates: true,
            phones: true,
            emails: true,
            dedupe: true,
            drop_empty_columns: true,
            ..Default::default()
        };
        let (h, out, r) = clean(&headers, rows, &opts).unwrap();
        assert_eq!(
            h,
            s(&["Ad", "E-posta", "Telefon", "Tutar", "Tarih", "Ad_2"])
        );
        assert_eq!(
            out[0],
            s(&[
                "Ayşe Yılmaz",
                "ayse@mail.com",
                "+905321234567",
                "1250.50",
                "2024-03-05",
                "x"
            ])
        );
        assert_eq!(
            out[1],
            s(&[
                "Can",
                "can@x.com",
                "+902165551122",
                "12",
                "31.02.2024",
                "y | extra"
            ])
        );
        assert_eq!(
            (
                r.rows_in,
                r.rows_out,
                r.duplicates_removed,
                r.empty_rows_removed
            ),
            (4, 2, 1, 1)
        );
        assert_eq!(
            (r.rows_padded, r.rows_truncated, r.nulls_normalized),
            (1, 1, 2)
        );
        assert_eq!(r.columns_dropped, s(&["column_6"]));
        assert_eq!(r.headers_renamed, 3);
    }

    #[test]
    fn dedupes_by_key_and_rejects_unknown_keys() {
        let h = s(&["id", "ad"]);
        let rows = vec![s(&["1", "a"]), s(&["1", "b"]), s(&["2", "a"])];
        let opts = Options {
            dedupe: true,
            keys: s(&["ID"]),
            ..Default::default()
        };
        let (_, out, r) = clean(&h, rows.clone(), &opts).unwrap();
        assert_eq!((out.len(), r.duplicates_removed), (2, 1));
        let bad = Options {
            dedupe: true,
            keys: s(&["nope"]),
            ..Default::default()
        };
        assert!(
            clean(&h, rows, &bad)
                .unwrap_err()
                .to_string()
                .contains("not found")
        );
    }

    #[test]
    fn leaves_values_alone_when_options_are_off() {
        let (_, out, _) = clean(
            &s(&["tel", "n"]),
            vec![s(&["0532 123 45 67", "1,5"])],
            &Options::default(),
        )
        .unwrap();
        assert_eq!(out[0], s(&["0532 123 45 67", "1,5"]));
    }
}

# csvclean

[![CI](https://github.com/yusuftopal-eng/csvclean/actions/workflows/ci.yml/badge.svg)](https://github.com/yusuftopal-eng/csvclean/actions/workflows/ci.yml)
![Rust](https://img.shields.io/badge/Rust-2024-orange)
![License](https://img.shields.io/badge/license-MIT-green)

A fast command-line tool, written in Rust, that cleans the CSV files real people send: Excel exports in the
Turkish code page, semicolon delimiters, `1.250,50` amounts, `05.03.2024` dates, phone numbers in five formats,
`NULL` / `N/A` / `-` placeholders, stray spaces and duplicate rows — and profiles the columns before you start.

![Terminal output](docs/terminal.svg)

## What it fixes

| Problem | Result |
|---|---|
| File saved by Turkish Excel (Windows-1254), with or without a UTF-8 BOM | detected and decoded; `--excel` writes a BOM so Excel opens the output correctly |
| `,` `;` tab or `|` delimiter | detected from the first lines, ignoring delimiters inside quotes |
| Stray, repeated or non-breaking spaces | collapsed and trimmed |
| `NULL`, `N/A`, `-`, `nan`, `yok`… | empty |
| `1.250,50` (`--decimal-comma`) | `1250.50` |
| `05.03.2024`, `5/3/2024` (`--dates`) | `2024-03-05`; impossible dates like `31.02.2024` are **left as they are**, never guessed |
| `0532 123 45 67`, `(532) 123-4567`, `+90 532…` (`--phones`, columns named tel/phone/gsm/cep) | `+905321234567` |
| `AYSE@Mail.com` (`--emails`, columns containing mail/posta) | `ayse@mail.com` |
| Duplicate rows (`--dedupe`, optionally `--key "Müşteri No"`) | first occurrence kept, case-insensitive |
| Rows with missing or extra cells | padded; non-empty extras are appended to the last column instead of being silently lost |
| Blank or duplicate headers | `column_9`, `Ad_2` |
| Columns that are always empty (`--drop-empty-columns`) | removed |

`--all` turns on every value fix. A summary goes to stderr (so stdout stays a clean CSV stream) and
`--report report.json` records every change, plus the detected encoding and delimiter.

`csvclean profile` shows, per column: inferred type (integer, decimal, date, e-mail, phone, boolean, text),
fill rate, distinct values, min/max for numbers and dates, the most common values, and how many values don't fit
the column's type. `--json` for machine-readable output.

## Install

Download a binary from [Releases](https://github.com/yusuftopal-eng/csvclean/releases) (Linux, Windows, macOS — built by
CI on every `v*` tag), or build from source:

```bash
cargo install --git https://github.com/yusuftopal-eng/csvclean
```

## Usage

```bash
csvclean profile customers.csv
csvclean clean customers.csv --all --dedupe --key "Müşteri No" -o clean.csv --report report.json
csvclean clean export.csv --decimal-comma --output-delimiter ";" --excel > for-excel.csv
csvclean clean --help
```

## Performance

300,000 rows (24 MB) with every fix and key-based de-duplication: **under 1 second** on one core
(release build, 1.3 MB static binary).

## Design

```
src/input.rs      encoding detection (UTF-8 / BOM / Windows-1254) and delimiter sniffing
src/normalize.rs  value fixes; each returns Some only when it is sure, otherwise the value is kept
src/clean.rs      headers, ragged rows, null tokens, de-duplication, empty columns, change report
src/profile.rs    type inference and column statistics
src/main.rs       clap CLI
tests/cli.rs      end-to-end tests of the binary on examples/musteriler.csv (a Windows-1254 file)
```

Principle: **never invent data**. A value is only changed when its meaning is unambiguous; everything else is
reported, not guessed.

## Development

```bash
cargo test                                 # 15 unit and integration tests
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

---

## Türkçe özet

Gerçek hayattaki dağınık CSV dosyalarını temizleyen, Rust ile yazılmış hızlı bir komut satırı aracı. Türkçe Excel'in
kaydettiği Windows-1254 kodlamasını ve noktalı virgül ayıracını kendisi tanır; `1.250,50` tutarlarını, `05.03.2024`
tarihlerini, farklı biçimlerde yazılmış telefon numaralarını (+90…) ve e-postaları düzeltir, `NULL`/`N/A` gibi boş
değerleri temizler, tekrar eden satırları siler. Emin olmadığı değeri asla tahminle değiştirmez (ör. 31.02.2024).
`profile` komutu sütun türlerini, doluluk oranını ve değer aralıklarını gösterir. 300 bin satırı 1 saniyenin altında işler.

## License

MIT

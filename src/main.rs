//! csvclean — fix messy CSV files (encodings, delimiters, Turkish number/date/phone formats, duplicates)
//! and profile their columns.

mod clean;
mod input;
mod normalize;
mod profile;

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};
use comfy_table::{Table, presets::UTF8_FULL_CONDENSED};
use std::io::Write;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "csvclean", version, about = "Clean and profile messy CSV files", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Clean a CSV file and write the result
    Clean(CleanArgs),
    /// Show column types, fill rates and value ranges
    Profile(ProfileArgs),
}

#[derive(Args)]
struct ReadArgs {
    /// Input CSV file
    input: PathBuf,
    /// Input delimiter (detected automatically when omitted): , ; tab |
    #[arg(short, long, value_parser = parse_delimiter)]
    delimiter: Option<u8>,
}

#[derive(Args)]
struct CleanArgs {
    #[command(flatten)]
    read: ReadArgs,
    /// Output file (stdout when omitted)
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Output delimiter
    #[arg(long, default_value = ",", value_parser = parse_delimiter)]
    output_delimiter: u8,
    /// Convert 1.234,56 to 1234.56
    #[arg(long)]
    decimal_comma: bool,
    /// Convert day-first dates (31.12.2024) to ISO 8601 (2024-12-31)
    #[arg(long)]
    dates: bool,
    /// Normalise Turkish phone numbers to +90… in columns named tel/phone/gsm/cep
    #[arg(long)]
    phones: bool,
    /// Lower-case e-mail addresses in columns whose name contains "mail"
    #[arg(long)]
    emails: bool,
    /// Remove duplicate rows (case-insensitive)
    #[arg(long)]
    dedupe: bool,
    /// Columns that identify a row for --dedupe, comma separated (default: whole row)
    #[arg(long, value_delimiter = ',', requires = "dedupe")]
    key: Vec<String>,
    /// Remove columns that are empty in every row
    #[arg(long)]
    drop_empty_columns: bool,
    /// Shortcut for every fix above except --dedupe and --drop-empty-columns
    #[arg(long)]
    all: bool,
    /// Write the change report as JSON to this file
    #[arg(long)]
    report: Option<PathBuf>,
    /// Write output with a UTF-8 BOM so Excel opens Turkish characters correctly
    #[arg(long)]
    excel: bool,
}

#[derive(Args)]
struct ProfileArgs {
    #[command(flatten)]
    read: ReadArgs,
    /// Print JSON instead of a table
    #[arg(long)]
    json: bool,
}

fn parse_delimiter(s: &str) -> Result<u8, String> {
    match s {
        "," | "comma" => Ok(b','),
        ";" | "semicolon" => Ok(b';'),
        "\\t" | "\t" | "tab" => Ok(b'\t'),
        "|" | "pipe" => Ok(b'|'),
        _ => Err(format!("unsupported delimiter '{s}' (use , ; tab |)")),
    }
}

fn delimiter_name(d: u8) -> &'static str {
    match d {
        b';' => "semicolon",
        b'\t' => "tab",
        b'|' => "pipe",
        _ => "comma",
    }
}

struct Table0 {
    headers: Vec<String>,
    rows: Vec<Vec<String>>,
    encoding: input::Encoding,
    delimiter: u8,
}

fn load(args: &ReadArgs) -> Result<Table0> {
    let (text, encoding) = input::read(&args.input)?;
    if text.trim().is_empty() {
        bail!("{} is empty", args.input.display());
    }
    let delimiter = args
        .delimiter
        .unwrap_or_else(|| input::sniff_delimiter(&text));
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .flexible(true)
        .has_headers(true)
        .from_reader(text.as_bytes());
    let headers: Vec<String> = reader.headers()?.iter().map(String::from).collect();
    let rows = reader
        .records()
        .enumerate()
        .map(|(i, r)| {
            r.map(|rec| rec.iter().map(String::from).collect())
                .with_context(|| format!("malformed CSV at data row {}", i + 1))
        })
        .collect::<Result<Vec<Vec<String>>>>()?;
    Ok(Table0 {
        headers,
        rows,
        encoding,
        delimiter,
    })
}

fn run_clean(a: CleanArgs) -> Result<()> {
    let t = load(&a.read)?;
    let opts = clean::Options {
        decimal_comma: a.decimal_comma || a.all,
        dates: a.dates || a.all,
        phones: a.phones || a.all,
        emails: a.emails || a.all,
        dedupe: a.dedupe,
        keys: a.key.clone(),
        drop_empty_columns: a.drop_empty_columns,
    };
    let (headers, rows, report) = clean::clean(&t.headers, t.rows, &opts)?;

    let sink: Box<dyn Write> = match &a.output {
        Some(p) => Box::new(
            std::fs::File::create(p).with_context(|| format!("cannot write {}", p.display()))?,
        ),
        None => Box::new(std::io::stdout().lock()),
    };
    let mut sink = std::io::BufWriter::new(sink);
    if a.excel {
        sink.write_all(b"\xEF\xBB\xBF")?;
    }
    let mut w = csv::WriterBuilder::new()
        .delimiter(a.output_delimiter)
        .from_writer(sink);
    w.write_record(&headers)?;
    for r in &rows {
        w.write_record(r)?;
    }
    w.flush()?;

    if let Some(p) = &a.report {
        let json = serde_json::json!({
            "input": { "file": a.read.input, "encoding": t.encoding.to_string(), "delimiter": delimiter_name(t.delimiter) },
            "changes": report,
        });
        std::fs::write(p, serde_json::to_string_pretty(&json)?)?;
    }
    // The summary goes to stderr so stdout stays a clean CSV stream.
    eprintln!(
        "{} ({}, {}): {} rows in, {} rows out · {} duplicates, {} empty rows removed · {} cells fixed",
        a.read.input.display(),
        t.encoding,
        delimiter_name(t.delimiter),
        report.rows_in,
        report.rows_out,
        report.duplicates_removed,
        report.empty_rows_removed,
        report.cells_trimmed
            + report.nulls_normalized
            + report.numbers_fixed
            + report.dates_fixed
            + report.phones_fixed
            + report.emails_fixed,
    );
    Ok(())
}

fn run_profile(a: ProfileArgs) -> Result<()> {
    let t = load(&a.read)?;
    let columns = profile::profile(&t.headers, &t.rows);
    if a.json {
        println!(
            "{}",
            serde_json::to_string_pretty(
                &serde_json::json!({ "rows": t.rows.len(), "columns": columns })
            )?
        );
        return Ok(());
    }
    println!(
        "{} · {} rows · {} · {}",
        a.read.input.display(),
        t.rows.len(),
        t.encoding,
        delimiter_name(t.delimiter)
    );
    let mut table = Table::new();
    table.load_style(UTF8_FULL_CONDENSED).set_header([
        "Column",
        "Type",
        "Filled",
        "Distinct",
        "Min",
        "Max",
        "Top values",
        "Odd",
    ]);
    for c in &columns {
        let pct = if t.rows.is_empty() {
            0.0
        } else {
            c.filled as f64 * 100.0 / t.rows.len() as f64
        };
        let top = c
            .top
            .iter()
            .map(|(v, n)| format!("{} ({n})", truncate(v, 18)))
            .collect::<Vec<_>>()
            .join(", ");
        table.add_row([
            c.name.clone(),
            format!("{:?}", c.kind).to_lowercase(),
            format!("{pct:.0}%"),
            c.distinct.to_string(),
            c.min.clone().unwrap_or_default(),
            c.max.clone().unwrap_or_default(),
            top,
            if c.outliers > 0 {
                c.outliers.to_string()
            } else {
                String::new()
            },
        ]);
    }
    println!("{table}");
    Ok(())
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n - 1).collect::<String>())
    }
}

fn main() {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Clean(a) => run_clean(a),
        Command::Profile(a) => run_profile(a),
    };
    if let Err(e) = result {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

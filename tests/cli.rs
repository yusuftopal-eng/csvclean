use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;

fn csvclean() -> Command {
    Command::cargo_bin("csvclean").unwrap()
}

#[test]
fn cleans_the_example_file() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.csv");
    let report = dir.path().join("report.json");
    csvclean()
        .args([
            "clean",
            "examples/musteriler.csv",
            "--all",
            "--dedupe",
            "--key",
            "Müşteri No",
            "-o",
        ])
        .arg(&out)
        .arg("--report")
        .arg(&report)
        .assert()
        .success()
        .stderr(predicate::str::contains(
            "Windows-1254, semicolon): 7 rows in, 5 rows out",
        ));

    let csv = fs::read_to_string(&out).unwrap();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 6);
    assert!(lines[0].starts_with("Müşteri No,Ad Soyad,E-posta,Telefon,Şehir"));
    assert_eq!(
        lines[1],
        "1001,Ayşe Yılmaz,ayse.yilmaz@example.com,+905321234567,İstanbul,2024-03-05,1250.50,,"
    );
    assert!(
        lines[4].contains(",31.02.2024,"),
        "invalid dates are kept as they are: {}",
        lines[4]
    );

    let r: serde_json::Value = serde_json::from_str(&fs::read_to_string(&report).unwrap()).unwrap();
    assert_eq!(r["input"]["encoding"], "Windows-1254");
    assert_eq!(r["changes"]["duplicates_removed"], 1);
    assert_eq!(r["changes"]["phones_fixed"], 6);
}

#[test]
fn writes_to_stdout_with_chosen_delimiter_and_excel_bom() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.csv");
    fs::write(&input, "a,b\n1,\"x, y\"\n").unwrap();
    let out = csvclean()
        .args(["clean", "--output-delimiter", ";", "--excel"])
        .arg(&input)
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, b"\xEF\xBB\xBFa;b\n1;x, y\n");
}

#[test]
fn profiles_as_table_and_json() {
    csvclean()
        .args(["profile", "examples/musteriler.csv"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("Son Sipariş").and(predicate::str::contains("2023-11-17")),
        );
    let out = csvclean()
        .args(["profile", "examples/musteriler.csv", "--json"])
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["rows"], 7);
    assert_eq!(v["columns"][6]["kind"], "decimal");
    assert_eq!(v["columns"][2]["kind"], "email");
}

#[test]
fn reports_errors_clearly() {
    csvclean()
        .args(["clean", "missing.csv"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("cannot read missing.csv"));
    csvclean()
        .args([
            "clean",
            "examples/musteriler.csv",
            "--dedupe",
            "--key",
            "nope",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("key column 'nope' not found"));
    csvclean()
        .args(["clean", "examples/musteriler.csv", "-d", "x"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("unsupported delimiter"));
    csvclean()
        .args(["clean", "examples/musteriler.csv", "--key", "a"])
        .assert()
        .failure();
}

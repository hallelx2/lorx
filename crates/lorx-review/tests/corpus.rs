//! HAL-2094: the seeded corpus. Each file under `tests/corpus/<category>/flag/` must give at
//! least one finding of that category (at low severity or above); each under `pass/` must give
//! none. Precision and recall are printed per category, and every miss and false alarm is
//! listed by file.
//!
//! `cargo test -p lorx-review --test corpus -- --nocapture` shows the table.

use std::path::Path;

use lorx_review::{Category, FactDiff, Severity, facts, review};

const CATEGORIES: &[(&str, Category)] = &[
    ("data-leak", Category::DataLeak),
    ("security", Category::Security),
    ("efficiency", Category::Efficiency),
];

/// Key-shaped values are assembled here from parts, so no file in the repository holds a
/// complete one for a secret scanner (or a reader) to mistake for real.
fn expand(text: &str) -> String {
    let stripe = ["sk", "_live_", "4eC39HqLyj", "WDarjtT1zdp7dc"].concat();
    let aws = ["AK", "IA", "IOSFODNN7", "EXAMPL3"].concat();
    let random = ["q8Zr4TfW1m", "Xn0pLk9sYb"].concat();
    text.replace("{{STRIPE_KEY}}", &stripe)
        .replace("{{AWS_KEY}}", &aws)
        .replace("{{RANDOM_VALUE}}", &random)
}

/// Whether a file, reviewed as newly added, gives a finding of this category.
fn flagged(path: &Path, category: Category) -> (bool, Vec<String>) {
    let bytes = expand(&std::fs::read_to_string(path).unwrap()).into_bytes();
    let name = path.file_name().unwrap().to_string_lossy();
    // Under src/ so the Rust pack gives it a module path.
    let f = facts(&format!("src/{name}"), &bytes);
    let r = review(FactDiff::new([(None, Some(&f))]));
    let hits: Vec<String> = r
        .findings
        .iter()
        .filter(|x| x.category == category && x.severity >= Severity::Low)
        .map(|x| format!("{} {}", x.rule, x.message))
        .collect();
    // Every finding carries evidence, and a rule the catalog (`lorx_review::rules`) lists, with
    // the category the catalog gives it: what people read about a rule is what it does.
    assert!(r.findings.iter().all(|x| !x.evidence.is_empty()));
    let catalog = lorx_review::rules();
    for x in &r.findings {
        let listed = catalog.iter().find(|c| c.id == x.rule);
        assert!(listed.is_some(), "{} is not in the rule catalog", x.rule);
        assert_eq!(listed.unwrap().category, x.category, "{}", x.rule);
        assert!(
            x.severity <= listed.unwrap().severity,
            "{} above its catalog severity",
            x.rule
        );
    }
    (!hits.is_empty(), hits)
}

fn files(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    v.sort();
    v
}

#[test]
fn corpus_precision_and_recall() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus");
    let mut problems = Vec::new();
    println!(
        "\n{:<12} {:>5} {:>5} {:>4} {:>4} {:>9} {:>7}",
        "category", "flag", "pass", "fn", "fp", "precision", "recall"
    );
    for (dir, category) in CATEGORIES {
        let flag = files(&root.join(dir).join("flag"));
        let pass = files(&root.join(dir).join("pass"));
        assert!(
            flag.len() >= 8 && pass.len() >= 8,
            "{dir}: at least 8 of each"
        );
        let mut tp = 0;
        let mut fp = 0;
        for f in &flag {
            if flagged(f, *category).0 {
                tp += 1;
            } else {
                problems.push(format!("missed: {}", f.display()));
            }
        }
        for f in &pass {
            let (hit, hits) = flagged(f, *category);
            if hit {
                fp += 1;
                problems.push(format!(
                    "false alarm: {} ({})",
                    f.display(),
                    hits.join("; ")
                ));
            }
        }
        let fn_ = flag.len() - tp;
        let precision = if tp + fp == 0 {
            1.0
        } else {
            tp as f64 / (tp + fp) as f64
        };
        let recall = tp as f64 / flag.len() as f64;
        println!(
            "{dir:<12} {:>5} {:>5} {fn_:>4} {fp:>4} {precision:>9.2} {recall:>7.2}",
            flag.len(),
            pass.len()
        );
    }
    for p in &problems {
        println!("  {p}");
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

//! Prints the facts of files, one per line, for writing detectors and the graph:
//! `cargo run -p lorx-review --example facts -- crates/lorx-server/src/api/secrets.rs [kind]`.

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let kind = (args.len() > 1).then(|| args.pop().unwrap());
    for path in args {
        let bytes = std::fs::read(&path).expect("readable");
        let f = lorx_review::facts(&path, &bytes);
        for fact in f.facts {
            let k = serde_json::to_value(fact.kind).unwrap();
            let k = k.as_str().unwrap();
            if kind.as_deref().is_none_or(|want| want == k) {
                println!("{path}:{} {k} {} = {}", fact.line, fact.key, fact.value);
            }
        }
    }
}

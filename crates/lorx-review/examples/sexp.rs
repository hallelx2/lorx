//! Prints a grammar's syntax tree for a snippet, for writing extractors:
//! `cargo run -p lorx-review --example sexp -- sql "SELECT 1"` (rust, ts, tsx or sql).

fn main() {
    let mut args = std::env::args().skip(1);
    let lang = args.next().unwrap_or_default();
    let src = args.next().unwrap_or_default();
    let language: tree_sitter::Language = match lang.as_str() {
        "sql" => tree_sitter_sequel::LANGUAGE.into(),
        "ts" => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        "tsx" => tree_sitter_typescript::LANGUAGE_TSX.into(),
        _ => tree_sitter_rust::LANGUAGE.into(),
    };
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&language).expect("grammar loads");
    let tree = parser.parse(&src, None).expect("parses");
    print(tree.root_node(), &src, 0);
}

fn print(node: tree_sitter::Node, src: &str, depth: usize) {
    let text = if node.child_count() == 0 {
        &src[node.byte_range()]
    } else {
        ""
    };
    println!("{}{} {}", "  ".repeat(depth), node.kind(), text);
    let mut cursor = node.walk();
    for (i, child) in node.children(&mut cursor).enumerate() {
        let name = node.field_name_for_child(i as u32).unwrap_or("");
        if !name.is_empty() {
            println!("{}[{name}]", "  ".repeat(depth + 1));
        }
        print(child, src, depth + 1);
    }
}

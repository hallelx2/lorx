pub fn unique(items: &[Item]) -> std::collections::HashSet<u64> {
    let mut seen = std::collections::HashSet::new();
    for item in items {
        seen.insert(item.id);
    }
    seen
}

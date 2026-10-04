pub fn pairs(items: &[u32]) -> usize {
    let mut n = 0;
    for a in items {
        for b in items {
            if a == b { n += 1; }
        }
    }
    n
}

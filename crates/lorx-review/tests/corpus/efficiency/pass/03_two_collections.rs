pub fn cross(left: &[u32], right: &[u32]) -> usize {
    let mut n = 0;
    for a in left {
        for b in right {
            if a == b { n += 1; }
        }
    }
    n
}

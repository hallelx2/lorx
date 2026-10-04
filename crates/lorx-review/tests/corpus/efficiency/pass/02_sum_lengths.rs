pub fn total(items: &[String]) -> usize {
    let mut sum = 0;
    for x in items {
        sum += x.len();
    }
    sum
}

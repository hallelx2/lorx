pub fn by_id(items: &[Item], id: u64) -> Option<&Item> {
    items.iter().find(|x| x.id == id)
}

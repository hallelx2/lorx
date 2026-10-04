pub fn all(client: &Client, url: &str) -> Vec<Repo> {
    let mut out = Vec::new();
    for page in 1.. {
        let batch: Vec<Repo> = client.get(format!("{url}?page={page}")).send().unwrap().json().unwrap();
        if batch.is_empty() {
            break;
        }
        out.extend(batch);
    }
    out
}

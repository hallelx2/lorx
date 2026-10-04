pub fn client() -> Client {
    let api_key = std::env::var("API_KEY").unwrap();
    Client::new(&api_key)
}

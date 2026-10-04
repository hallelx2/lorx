pub fn ping(client: &Client, urls: &[String]) {
    urls.iter().for_each(|u| {
        let _ = client.get(u).send();
    });
}

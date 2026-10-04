impl Svc {
    pub async fn save_all(&self, jobs: &[Job]) {
        for job in jobs {
            self.store.insert(job).await;
        }
    }
}

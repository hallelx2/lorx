pub fn lease(job: &Job, token: &str) {
    tracing::info!("leased job {} with token {token}", job.id);
}

pub fn show(token: &Secret) {
    tracing::debug!("using {}", token.as_str());
}

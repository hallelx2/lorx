pub async fn touch(token: &Token) {
    tracing::warn!(error = %e, token = %token.id, "could not record a token's last use");
}

pub fn missing() -> anyhow::Result<()> {
    anyhow::bail!(AuthError::MissingApiKey);
}

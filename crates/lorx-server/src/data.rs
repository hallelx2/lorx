//! The data directory: `repos/` holds bare git repositories (Step 2), `tmp/` is scratch space
//! on the same filesystem so files can be moved into place atomically.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct DataDir {
    root: PathBuf,
}

impl DataDir {
    /// Creates the layout if missing and returns it with an absolute root.
    pub async fn prepare(root: &Path) -> std::io::Result<Self> {
        tokio::fs::create_dir_all(root).await?;
        let root = tokio::fs::canonicalize(root).await?;
        for sub in ["repos", "tmp"] {
            tokio::fs::create_dir_all(root.join(sub)).await?;
        }
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn repos(&self) -> PathBuf {
        self.root.join("repos")
    }

    /// A repository's bare git directory, by id (so renames never move it).
    pub fn repo(&self, id: &str) -> PathBuf {
        self.repos().join(format!("{id}.git"))
    }

    pub fn tmp(&self) -> PathBuf {
        self.root.join("tmp")
    }

    /// The server secret in `<root>/secret.key`, created on first start (32 random bytes, hex,
    /// readable only by the owner).
    pub async fn secret_key(&self) -> std::io::Result<Vec<u8>> {
        let path = self.root.join("secret.key");
        match tokio::fs::read_to_string(&path).await {
            Ok(s) => parse_secret(&path, &s),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let key = rand::random::<[u8; 32]>().to_vec();
                let tmp = self
                    .tmp()
                    .join(format!("secret.key.{}", std::process::id()));
                tokio::fs::write(&tmp, hex::encode(&key)).await?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    tokio::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))
                        .await?;
                }
                // Linking into place fails if the file already exists, so two servers starting at once
                // end up agreeing on one key.
                match tokio::fs::hard_link(&tmp, &path).await {
                    Ok(()) => {
                        tokio::fs::remove_file(&tmp).await?;
                        Ok(key)
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                        tokio::fs::remove_file(&tmp).await?;
                        parse_secret(&path, &tokio::fs::read_to_string(&path).await?)
                    }
                    Err(e) => Err(e),
                }
            }
            Err(e) => Err(e),
        }
    }

    /// The SSH server's host key, `<root>/ssh_host_ed25519_key` (OpenSSH format, owner-only).
    pub fn ssh_host_key(&self) -> PathBuf {
        self.root.join("ssh_host_ed25519_key")
    }

    /// Proves the directory is writable: writes, reads back and removes a probe file.
    pub async fn check_writable(&self) -> std::io::Result<()> {
        // Unique per call: concurrent health checks must not delete each other's probe.
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let probe = self
            .tmp()
            .join(format!(".probe-{}-{n}", std::process::id()));
        tokio::fs::write(&probe, b"lorx").await?;
        let back = tokio::fs::read(&probe).await?;
        tokio::fs::remove_file(&probe).await?;
        if back != b"lorx" {
            return Err(std::io::Error::other(
                "probe file read back different bytes",
            ));
        }
        Ok(())
    }
}

/// A secret key file's contents: hex, at least 32 bytes.
fn parse_secret(path: &Path, contents: &str) -> std::io::Result<Vec<u8>> {
    let key = hex::decode(contents.trim())
        .map_err(|e| std::io::Error::other(format!("{}: {e}", path.display())))?;
    if key.len() < 32 {
        return Err(std::io::Error::other(format!(
            "{} holds {} bytes; a secret key needs at least 32 (delete it to generate a new one)",
            path.display(),
            key.len()
        )));
    }
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_secret_is_created_once_and_kept_private() {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::prepare(dir.path()).await.unwrap();
        let first = data.secret_key().await.unwrap();
        assert_eq!(first.len(), 32);
        assert_eq!(
            data.secret_key().await.unwrap(),
            first,
            "read back, not regenerated"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(data.root().join("secret.key"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[tokio::test]
    async fn a_short_or_garbled_secret_refuses_to_start() {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::prepare(dir.path()).await.unwrap();
        let path = data.root().join("secret.key");
        std::fs::write(&path, hex::encode([7u8; 8])).unwrap();
        let err = data.secret_key().await.unwrap_err().to_string();
        assert!(err.contains("holds 8 bytes"), "{err}");
        std::fs::write(&path, "not hex").unwrap();
        assert!(data.secret_key().await.is_err());
    }
}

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

    pub fn tmp(&self) -> PathBuf {
        self.root.join("tmp")
    }

    /// The server secret in `<root>/secret.key`, created on first start (32 random bytes, hex,
    /// readable only by the owner).
    pub async fn secret_key(&self) -> std::io::Result<Vec<u8>> {
        let path = self.root.join("secret.key");
        match tokio::fs::read_to_string(&path).await {
            Ok(s) => hex::decode(s.trim())
                .map_err(|e| std::io::Error::other(format!("{}: {e}", path.display()))),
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
                        let s = tokio::fs::read_to_string(&path).await?;
                        hex::decode(s.trim()).map_err(std::io::Error::other)
                    }
                    Err(e) => Err(e),
                }
            }
            Err(e) => Err(e),
        }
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

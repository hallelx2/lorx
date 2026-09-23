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

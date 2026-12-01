use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::backend::xdg;
use crate::model::StoreError;

static ASKPASS_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn vault_path() -> PathBuf {
    xdg::config_dir().join(".auth_vault")
}

pub fn has_saved_password() -> bool {
    vault_path().is_file()
}

pub fn save_password(password: &str) -> Result<(), StoreError> {
    let path = vault_path();
    xdg::atomic_write_with_mode(&path, password.as_bytes(), Some(0o600))?;
    Ok(())
}

pub fn load_password() -> Option<String> {
    let path = vault_path();
    let content = fs::read_to_string(path).ok()?;
    if content.is_empty() {
        None
    } else {
        Some(content)
    }
}

pub fn clear_password() {
    let path = vault_path();
    if path.is_file() {
        if let Ok(meta) = fs::metadata(&path) {
            let zeros = vec![0u8; meta.len() as usize];
            let _ = fs::write(&path, zeros);
        }
        let _ = fs::remove_file(&path);
    }
}

pub async fn verify_sudo_password(password: &str) -> bool {
    let Ok(mut child) = Command::new("sudo")
        .args(["-S", "-k", "-v"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };

    if let Some(mut stdin) = child.stdin.take() {
        let payload = format!("{password}\n");
        let _ = stdin.write_all(payload.as_bytes()).await;
        let _ = stdin.shutdown().await;
    }

    child
        .wait()
        .await
        .map(|s| s.success())
        .unwrap_or(false)
}

pub struct EphemeralAskpass {
    pub path: PathBuf,
}

impl EphemeralAskpass {
    pub fn create(password: &str) -> Option<Self> {
        let base = xdg::private_runtime_dir().ok()?;
        let seq = ASKPASS_SEQ.fetch_add(1, Ordering::Relaxed);
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = base.join(format!(
            "imperium-askpass-{}-{}-{}.sh",
            std::process::id(),
            nonce,
            seq
        ));

        let escaped = password.replace('\'', "'\\''");
        let script = format!("#!/bin/sh\nprintf '%s\\n' '{}'\n", escaped);

        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o700)
            .open(&path)
            .ok()?;
        if file.write_all(script.as_bytes()).is_err() || file.flush().is_err() {
            drop(file);
            let _ = fs::remove_file(&path);
            return None;
        }

        Some(Self { path })
    }
}

impl Drop for EphemeralAskpass {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn test_ephemeral_askpass_creates_and_cleans_up() {
        let p = {
            let helper = EphemeralAskpass::create("s3cr'et").expect("create askpass");
            assert!(helper.path.is_file());
            let mode = fs::metadata(&helper.path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700);
            helper.path.clone()
        };
        assert!(!p.exists());
    }
}

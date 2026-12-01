use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

use serde::Deserialize;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::backend::{auth, xdg};
use crate::model::StoreError;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const REPO_SLUG: &str = "TheFarNickel/Imperium-Arcore";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppTarget {
    Gui,
    Tui,
}

impl AppTarget {
    pub fn binary_name(self) -> &'static str {
        match self {
            AppTarget::Gui => "imperium-arcore",
            AppTarget::Tui => "imperium-arcore-tui",
        }
    }

    pub fn tarball_name(self) -> &'static str {
        match self {
            AppTarget::Gui => "imperium-arcore-linux-x86_64.tar.gz",
            AppTarget::Tui => "imperium-arcore-tui-linux-x86_64.tar.gz",
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppReleaseInfo {
    pub version: String,
    pub tag: String,
    pub notes: String,
    pub asset_name: String,
    pub download_url: String,
    pub checksums_url: Option<String>,
    pub html_url: String,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent(format!("imperium-arcore/{CURRENT_VERSION}"))
            .build()
            .expect("failed to build updater HTTP client")
    })
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let clean = raw
        .trim()
        .trim_start_matches('v')
        .trim_start_matches('V')
        .split('-')
        .next()?;
    let mut parts = clean.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, remote: &str) -> bool {
    match (parse_semver(current), parse_semver(remote)) {
        (Some(c), Some(r)) => r > c,
        _ => false,
    }
}

pub fn local_icon_path() -> PathBuf {
    let base = if let Ok(xdg_data) = std::env::var("XDG_DATA_HOME") {
        if !xdg_data.trim().is_empty() {
            PathBuf::from(xdg_data)
        } else {
            home_dir().join(".local/share")
        }
    } else {
        home_dir().join(".local/share")
    };
    base.join("icons/hicolor/256x256/apps/imperium-arcore.png")
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn ensure_desktop_icon_installed(icon_bytes: &[u8]) {
    let icon_path = local_icon_path();
    let needs_icon = fs::metadata(&icon_path)
        .map(|m| m.len() == 0)
        .unwrap_or(true);
    let mut changed = false;

    if needs_icon && xdg::atomic_write(&icon_path, icon_bytes).is_ok() {
        changed = true;
    }

    let apps_dir = xdg::user_applications_dir();
    let desktop_path = apps_dir.join("io.github.imperium_arcore.App.desktop");
    let icon_str = icon_path.to_string_lossy();

    if desktop_path.is_file() {
        if let Ok(content) = fs::read_to_string(&desktop_path) {
            if content.contains("Icon=imperium-arcore\n")
                || content.ends_with("Icon=imperium-arcore")
            {
                let updated = content.replace("Icon=imperium-arcore", &format!("Icon={icon_str}"));
                if xdg::atomic_write(&desktop_path, updated.as_bytes()).is_ok() {
                    changed = true;
                }
            }
        }
    } else if let Ok(exe) = std::env::current_exe() {
        let exe_str = exe.to_string_lossy();
        let desktop_body = format!(
            "[Desktop Entry]\nType=Application\nName=Imperium Arcore\nGenericName=Universal Package Manager\nComment=Sovereign Rust App Store for Arch Official, Chaotic-AUR, AUR, Flatpak, and AppImages\nExec={exe_str}\nIcon={icon_str}\nTerminal=false\nCategories=System;PackageManager;\nKeywords=arch;aur;flatpak;appimage;pacman;store;package;\nStartupWMClass=io.github.imperium_arcore.App\n"
        );
        if xdg::atomic_write(&desktop_path, desktop_body.as_bytes()).is_ok() {
            changed = true;
        }
    }

    if changed {
        refresh_icon_and_desktop_caches(&icon_path, &apps_dir);
    }
}

fn refresh_icon_and_desktop_caches(icon_path: &Path, apps_dir: &Path) {
    if let Some(hicolor_dir) = icon_path
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
    {
        let _ = std::process::Command::new("gtk-update-icon-cache")
            .args(["-f", "-t"])
            .arg(hicolor_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
    let _ = std::process::Command::new("update-desktop-database")
        .arg(apps_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

pub async fn check_for_app_update(target: AppTarget) -> Result<Option<AppReleaseInfo>, StoreError> {
    if std::env::consts::ARCH != "x86_64" {
        return Ok(None);
    }

    let url = format!("https://api.github.com/repos/{REPO_SLUG}/releases/latest");
    let mut req = http_client().get(&url);
    if let Ok(token) = std::env::var("GITHUB_TOKEN") {
        let trimmed = token.trim();
        if !trimmed.is_empty() {
            req = req.bearer_auth(trimmed);
        }
    }

    let resp = req.send().await?;
    if !resp.status().is_success() {
        return Err(StoreError::GitHub(format!(
            "Update check failed ({})",
            resp.status()
        )));
    }

    let rel: GhRelease = resp.json().await?;
    if !is_newer_version(CURRENT_VERSION, &rel.tag_name) {
        return Ok(None);
    }

    let expected = target.tarball_name();
    let Some(asset) = rel.assets.iter().find(|a| a.name == expected) else {
        return Ok(None);
    };
    let checksums_url = rel
        .assets
        .iter()
        .find(|a| a.name == "SHA256SUMS.txt")
        .map(|a| a.browser_download_url.clone());

    let version = rel
        .tag_name
        .trim_start_matches('v')
        .trim_start_matches('V')
        .to_string();

    Ok(Some(AppReleaseInfo {
        version,
        tag: rel.tag_name,
        notes: rel.body,
        asset_name: asset.name.clone(),
        download_url: asset.browser_download_url.clone(),
        checksums_url,
        html_url: rel.html_url,
    }))
}

pub async fn download_and_install_update<F>(
    info: &AppReleaseInfo,
    target: AppTarget,
    use_saved_auth: bool,
    on_progress: F,
) -> Result<PathBuf, StoreError>
where
    F: Fn(String),
{
    let base = xdg::private_runtime_dir()?;
    let stage = base.join(format!(
        "self-update-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    ));
    fs::create_dir_all(&stage)?;
    let _ = fs::set_permissions(&stage, fs::Permissions::from_mode(0o700));

    let res = run_update_pipeline(&stage, info, target, use_saved_auth, &on_progress).await;
    let _ = fs::remove_dir_all(&stage);
    res
}

async fn run_update_pipeline<F>(
    stage: &Path,
    info: &AppReleaseInfo,
    target: AppTarget,
    use_saved_auth: bool,
    on_progress: &F,
) -> Result<PathBuf, StoreError>
where
    F: Fn(String),
{
    on_progress(format!("Downloading {}...", info.tag));
    let tarball_path = stage.join(&info.asset_name);

    let mut resp = http_client()
        .get(&info.download_url)
        .send()
        .await?
        .error_for_status()?;
    let mut file = tokio::fs::File::create(&tarball_path).await?;
    let mut downloaded: u64 = 0;
    let mut last_mb: u64 = 0;
    while let Some(chunk) = resp.chunk().await? {
        file.write_all(&chunk).await?;
        downloaded += chunk.len() as u64;
        let mb = downloaded / (1024 * 1024);
        if mb > last_mb {
            last_mb = mb;
            on_progress(format!(
                "Downloading {} ({:.1} MiB)...",
                info.tag,
                downloaded as f64 / (1024.0 * 1024.0)
            ));
        }
    }
    file.flush().await?;
    drop(file);

    if let Some(ref sums_url) = info.checksums_url {
        on_progress("Verifying SHA-256 checksum...".to_string());
        let sums_resp = http_client().get(sums_url).send().await?;
        if sums_resp.status().is_success() {
            let sums_text = sums_resp.text().await?;
            let sums_path = stage.join("SHA256SUMS.txt");
            fs::write(&sums_path, sums_text)?;
            let status = Command::new("sha256sum")
                .args(["-c", "--ignore-missing", "--status", "SHA256SUMS.txt"])
                .current_dir(stage)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await?;
            if !status.success() {
                return Err(StoreError::Command {
                    cmd: "sha256sum".into(),
                    message: "Downloaded archive failed SHA-256 verification".into(),
                });
            }
        }
    }

    on_progress("Extracting update...".to_string());
    let tar_status = Command::new("tar")
        .arg("-xzf")
        .arg(&tarball_path)
        .arg("-C")
        .arg(stage)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await?;
    if !tar_status.success() {
        return Err(StoreError::Command {
            cmd: "tar".into(),
            message: "Failed to extract update archive".into(),
        });
    }

    let bin_name = target.binary_name();
    let new_bin = stage.join(bin_name);
    if !new_bin.is_file() {
        return Err(StoreError::NotFound(format!(
            "Binary '{bin_name}' missing in update archive"
        )));
    }
    fs::set_permissions(&new_bin, fs::Permissions::from_mode(0o755))?;

    let target_exe = std::env::current_exe()
        .ok()
        .filter(|p| p.file_name().and_then(|n| n.to_str()) == Some(bin_name))
        .unwrap_or_else(|| home_dir().join(".local/bin").join(bin_name));

    on_progress(format!("Installing {}...", info.tag));
    install_binary_atomic_or_elevated(&new_bin, &target_exe, use_saved_auth).await?;

    let extracted_icon = stage.join("imperium-arcore.png");
    if extracted_icon.is_file() {
        if let Ok(bytes) = fs::read(&extracted_icon) {
            let icon_dest = local_icon_path();
            let _ = xdg::atomic_write(&icon_dest, &bytes);
            refresh_icon_and_desktop_caches(&icon_dest, &xdg::user_applications_dir());
        }
    }

    on_progress(format!("Updated to {}!", info.tag));
    Ok(target_exe)
}

async fn install_binary_atomic_or_elevated(
    src_bin: &Path,
    dest_exe: &Path,
    use_saved_auth: bool,
) -> Result<(), StoreError> {
    let parent = dest_exe.parent().unwrap_or_else(|| Path::new("."));
    let tmp_dest = parent.join(format!(
        ".{}.update.{}",
        dest_exe
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("imperium"),
        std::process::id()
    ));

    let direct_ok = (|| -> std::io::Result<()> {
        fs::create_dir_all(parent)?;
        fs::copy(src_bin, &tmp_dest)?;
        fs::set_permissions(&tmp_dest, fs::Permissions::from_mode(0o755))?;
        fs::rename(&tmp_dest, dest_exe)?;
        Ok(())
    })();

    if direct_ok.is_ok() {
        return Ok(());
    }
    let _ = fs::remove_file(&tmp_dest);

    let askpass = if use_saved_auth {
        auth::load_password().and_then(|pwd| auth::EphemeralAskpass::create(&pwd))
    } else {
        None
    };

    let mut cmd = if askpass.is_some() {
        let mut c = Command::new("sudo");
        c.arg("-A");
        c
    } else {
        Command::new("pkexec")
    };
    if let Some(ref helper) = askpass {
        cmd.env("SUDO_ASKPASS", &helper.path);
    }

    let status = cmd
        .arg("install")
        .arg("-Dm755")
        .arg(src_bin)
        .arg(dest_exe)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await?;

    if status.success() {
        Ok(())
    } else {
        Err(StoreError::Command {
            cmd: "install".into(),
            message: "Permission denied installing update".into(),
        })
    }
}

pub fn spawn_restarted_app(exe_path: &Path) -> Result<(), StoreError> {
    std::process::Command::new(exe_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semver_comparison() {
        assert_eq!(parse_semver("v0.1.5"), Some((0, 1, 5)));
        assert_eq!(parse_semver("0.2.0-beta.1"), Some((0, 2, 0)));
        assert!(is_newer_version("0.1.4", "v0.1.5"));
        assert!(is_newer_version("0.1.4", "v0.2.0"));
        assert!(!is_newer_version("0.1.5", "v0.1.5"));
        assert!(!is_newer_version("0.1.5", "v0.1.4"));
    }
}

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PackageSource {
    Official(String),
    ChaoticAur,
    Aur,
    Flatpak(String),
    AppImage,
}

impl PackageSource {
    pub fn label(&self) -> &str {
        match self {
            PackageSource::Official(repo) => repo.as_str(),
            PackageSource::ChaoticAur => "Chaotic",
            PackageSource::Aur => "AUR",
            PackageSource::Flatpak(remote) => {
                if remote.is_empty() {
                    "Flatpak"
                } else {
                    remote.as_str()
                }
            }
            PackageSource::AppImage => "AppImage",
        }
    }

    pub fn is_aur(&self) -> bool {
        matches!(self, PackageSource::Aur)
    }

    pub fn is_flatpak(&self) -> bool {
        matches!(self, PackageSource::Flatpak(_))
    }

    pub fn is_appimage(&self) -> bool {
        matches!(self, PackageSource::AppImage)
    }

    pub fn is_chaotic(&self) -> bool {
        matches!(self, PackageSource::ChaoticAur)
    }

    pub fn is_pacman_repo(&self) -> bool {
        matches!(
            self,
            PackageSource::Official(_) | PackageSource::ChaoticAur
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppImageEntry {
    pub id: String,
    pub name: String,
    pub file_path: String,
    pub icon_path: Option<String>,
    pub desktop_path: String,
    #[serde(default)]
    pub exec_args: String,
    #[serde(default)]
    pub env_vars: String,
    #[serde(default)]
    pub categories: String,
    #[serde(default)]
    pub github_repo: Option<String>,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub comment: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PackageSummary {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub source: PackageSource,
    pub installed: bool,
    pub installed_version: Option<String>,
    pub votes: Option<u32>,
    pub popularity: Option<f64>,
    pub out_of_date: Option<i64>,
    pub icon_hint: Option<String>,
}

impl PackageSummary {
    pub fn monogram(&self) -> String {
        self.name
            .chars()
            .find(|c| c.is_alphanumeric())
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "?".to_string())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PackageDetail {
    pub summary: PackageSummary,
    pub package_base: Option<String>,
    pub url: Option<String>,
    pub maintainer: Option<String>,
    pub licenses: Vec<String>,
    pub depends: Vec<String>,
    pub make_depends: Vec<String>,
    pub opt_depends: Vec<String>,
    pub permissions: Vec<String>,
    pub installed_size: Option<String>,
    pub download_size: Option<String>,
    pub screenshots: Vec<String>,
    pub appimage: Option<AppImageEntry>,
    pub can_launch: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateItem {
    pub id: String,
    pub name: String,
    pub old_version: String,
    pub new_version: String,
    pub source: PackageSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceFilter {
    All,
    Official,
    Aur,
    Flatpak,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstalledFilter {
    All,
    Official,
    Aur,
    Flatpak,
    AppImage,
    Explicit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskKind {
    Install {
        id: String,
        name: String,
        source: PackageSource,
    },
    Remove {
        id: String,
        name: String,
        source: PackageSource,
    },
    UpdateAll,
    UpdatePackage {
        id: String,
        name: String,
        source: PackageSource,
    },
    DownloadAppImageGitHub {
        repo: String,
    },
    UpdateAppImage {
        id: String,
        name: String,
    },
    CleanOrphans {
        packages: Vec<String>,
    },
    ClearPackageCache,
    SetInstallReason {
        id: String,
        as_explicit: bool,
    },
    EnableChaoticAur,
}

impl TaskKind {
    pub fn label(&self) -> String {
        match self {
            TaskKind::Install { name, .. } => format!("Installing {name}"),
            TaskKind::Remove { name, .. } => format!("Removing {name}"),
            TaskKind::UpdateAll => "Updating all packages (System + AUR + Flatpak + AppImages)"
                .to_string(),
            TaskKind::UpdatePackage { name, .. } => format!("Updating {name}"),
            TaskKind::DownloadAppImageGitHub { repo } => {
                format!("Downloading AppImage from {repo}")
            }
            TaskKind::UpdateAppImage { name, .. } => format!("Updating AppImage {name}"),
            TaskKind::CleanOrphans { packages } => {
                format!("Cleaning {} orphaned packages", packages.len())
            }
            TaskKind::ClearPackageCache => "Clearing pacman package cache".to_string(),
            TaskKind::SetInstallReason { id, as_explicit } => {
                if *as_explicit {
                    format!("Marking {id} as explicitly installed")
                } else {
                    format!("Marking {id} as dependency")
                }
            }
            TaskKind::EnableChaoticAur => "Enabling Chaotic-AUR repository".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskEvent {
    Started {
        label: String,
    },
    LogLine(String),
    Finished {
        label: String,
        success: bool,
        message: String,
    },
    QueueUpdated {
        pending: usize,
    },
}

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("Command `{cmd}` failed: {message}")]
    Command { cmd: String, message: String },

    #[error("Network request failed: {0}")]
    Network(#[from] reqwest::Error),

    #[error("AUR RPC error: {0}")]
    AurRpc(String),

    #[error("GitHub API error: {0}")]
    GitHub(String),

    #[error("AppImage error: {0}")]
    AppImage(String),

    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Package not found: {0}")]
    NotFound(String),

    #[error("Pacman database is locked (/var/lib/pacman/db.lck)")]
    DbLocked,

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_package_source_labels_and_predicates() {
        assert_eq!(PackageSource::Aur.label(), "AUR");
        assert!(PackageSource::Aur.is_aur());
        assert_eq!(PackageSource::ChaoticAur.label(), "Chaotic");
        assert!(PackageSource::ChaoticAur.is_chaotic());
        assert!(PackageSource::ChaoticAur.is_pacman_repo());
        assert_eq!(PackageSource::Flatpak("flathub".into()).label(), "flathub");
        assert!(PackageSource::Flatpak("flathub".into()).is_flatpak());
        assert_eq!(PackageSource::AppImage.label(), "AppImage");
        assert!(PackageSource::AppImage.is_appimage());
    }
}

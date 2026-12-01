use std::collections::HashMap;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Deserialize;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::backend::xdg;
use crate::model::{
    AppImageEntry, PackageDetail, PackageSource, PackageSummary, StoreError, UpdateItem,
};

static REGISTRY_LOCK: Mutex<()> = Mutex::new(());
static EXTRACT_SEQ: AtomicU64 = AtomicU64::new(0);
static GITHUB_RELEASE_CACHE: OnceLock<Mutex<HashMap<String, (Instant, GitHubAppImageRelease)>>> =
    OnceLock::new();
const GITHUB_CACHE_TTL: Duration = Duration::from_secs(600);

fn github_http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .user_agent("imperium-arcore/0.1.4")
            .build()
            .expect("failed to build GitHub HTTP client")
    })
}

pub fn data_dir() -> PathBuf {
    xdg::data_dir()
}

pub fn registry_path() -> PathBuf {
    data_dir().join("appimages.json")
}

pub fn appimage_icons_dir() -> PathBuf {
    data_dir().join("icons")
}

pub fn applications_dir() -> PathBuf {
    xdg::user_applications_dir()
}

pub fn slugify_id(name: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    slug.trim_matches('-').to_string()
}

pub fn normalize_github_repo(input: &str) -> Option<String> {
    let trimmed = input.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let cleaned = trimmed
        .strip_prefix("https://github.com/")
        .or_else(|| trimmed.strip_prefix("http://github.com/"))
        .or_else(|| trimmed.strip_prefix("github.com/"))
        .unwrap_or(trimmed);
    let parts: Vec<&str> = cleaned.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() >= 2 {
        Some(format!(
            "{}/{}",
            parts[0],
            parts[1].trim_end_matches(".git")
        ))
    } else {
        None
    }
}

pub fn load_registry() -> Vec<AppImageEntry> {
    load_registry_from(&registry_path())
}

pub fn load_registry_from(path: &Path) -> Vec<AppImageEntry> {
    let Ok(content) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str(&content).unwrap_or_default()
}

pub fn save_registry(entries: &[AppImageEntry]) -> Result<(), StoreError> {
    save_registry_to(&registry_path(), entries)
}

pub fn save_registry_to(path: &Path, entries: &[AppImageEntry]) -> Result<(), StoreError> {
    let json = serde_json::to_string_pretty(entries)?;
    xdg::atomic_write(path, json.as_bytes())?;
    Ok(())
}

pub fn entry_to_summary(entry: &AppImageEntry) -> PackageSummary {
    PackageSummary {
        id: entry.id.clone(),
        name: entry.name.clone(),
        version: if entry.version.is_empty() {
            "local".to_string()
        } else {
            entry.version.clone()
        },
        description: if entry.comment.is_empty() {
            entry.file_path.clone()
        } else {
            entry.comment.clone()
        },
        source: PackageSource::AppImage,
        installed: true,
        installed_version: Some(if entry.version.is_empty() {
            "local".to_string()
        } else {
            entry.version.clone()
        }),
        votes: None,
        popularity: None,
        out_of_date: None,
        icon_hint: entry.icon_path.clone(),
    }
}

pub fn entry_to_detail(entry: &AppImageEntry) -> PackageDetail {
    let size = std::fs::metadata(&entry.file_path)
        .ok()
        .map(|m| format!("{:.1} MiB", m.len() as f64 / (1024.0 * 1024.0)));
    let url = entry
        .github_repo
        .as_ref()
        .map(|r| format!("https://github.com/{r}"));
    PackageDetail {
        summary: entry_to_summary(entry),
        package_base: None,
        url,
        maintainer: entry.github_repo.clone(),
        licenses: Vec::new(),
        depends: Vec::new(),
        make_depends: Vec::new(),
        opt_depends: Vec::new(),
        permissions: Vec::new(),
        installed_size: size,
        download_size: None,
        screenshots: Vec::new(),
        appimage: Some(entry.clone()),
        can_launch: Path::new(&entry.file_path).is_file(),
    }
}

pub fn has_fuse2() -> bool {
    Path::new("/usr/lib/libfuse.so.2").exists() || Path::new("/usr/lib64/libfuse.so.2").exists()
}

pub struct AppImageCatalogItem {
    pub id: &'static str,
    pub name: &'static str,
    pub repo: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    pub icon_name: &'static str,
}

const APPIMAGE_CATALOG: &[AppImageCatalogItem] = &[
    AppImageCatalogItem {
        id: "obsidian",
        name: "Obsidian",
        repo: "obsidianmd/obsidian-releases",
        category: "Notes",
        description: "Private, extensible Markdown knowledge base and second brain.",
        icon_name: "obsidian",
    },
    AppImageCatalogItem {
        id: "zen-browser",
        name: "Zen Browser",
        repo: "zen-browser/desktop",
        category: "Browsers",
        description: "Calm, fast, privacy-focused Firefox-based browser with vertical tabs.",
        icon_name: "zen-browser",
    },
    AppImageCatalogItem {
        id: "vesktop",
        name: "Vesktop",
        repo: "Vencord/Vesktop",
        category: "Chat",
        description: "Custom Discord desktop client with Vencord and Wayland screenshare audio.",
        icon_name: "vesktop",
    },
    AppImageCatalogItem {
        id: "localsend",
        name: "LocalSend",
        repo: "localsend/localsend",
        category: "Utilities",
        description: "Open-source cross-platform AirDrop alternative for local file sharing.",
        icon_name: "localsend",
    },
    AppImageCatalogItem {
        id: "heroic",
        name: "Heroic Games Launcher",
        repo: "Heroic-Games-Launcher/HeroicGamesLauncher",
        category: "Gaming",
        description: "Open-source launcher for Epic Games, GOG, and Amazon Prime Gaming.",
        icon_name: "heroic",
    },
    AppImageCatalogItem {
        id: "prismlauncher",
        name: "Prism Launcher",
        repo: "PrismLauncher/PrismLauncher",
        category: "Gaming",
        description: "Custom open-source Minecraft launcher with modpack and instance management.",
        icon_name: "org.prismlauncher.PrismLauncher",
    },
    AppImageCatalogItem {
        id: "pcsx2",
        name: "PCSX2",
        repo: "PCSX2/pcsx2",
        category: "Gaming",
        description: "Free and open-source PlayStation 2 emulator with Vulkan & Qt UI.",
        icon_name: "pcsx2",
    },
    AppImageCatalogItem {
        id: "duckstation",
        name: "DuckStation",
        repo: "stenzek/duckstation",
        category: "Gaming",
        description: "Fast, accurate PlayStation 1 emulator with upscaling and PGXP.",
        icon_name: "duckstation",
    },
    AppImageCatalogItem {
        id: "rpcs3",
        name: "RPCS3",
        repo: "RPCS3/rpcs3-binaries-linux",
        category: "Gaming",
        description: "Open-source Sony PlayStation 3 emulator and debugger.",
        icon_name: "rpcs3",
    },
    AppImageCatalogItem {
        id: "logseq",
        name: "Logseq",
        repo: "logseq/logseq",
        category: "Notes",
        description: "Privacy-first, open-source outliner and personal knowledge graph.",
        icon_name: "logseq",
    },
    AppImageCatalogItem {
        id: "bitwarden",
        name: "Bitwarden",
        repo: "bitwarden/clients",
        category: "Utilities",
        description: "Secure, open-source password manager across all your devices.",
        icon_name: "bitwarden",
    },
    AppImageCatalogItem {
        id: "keepassxc",
        name: "KeePassXC",
        repo: "keepassxreboot/keepassxc",
        category: "Utilities",
        description: "Cross-platform offline password manager using KeePass database format.",
        icon_name: "keepassxc",
    },
    AppImageCatalogItem {
        id: "rustdesk",
        name: "RustDesk",
        repo: "rustdesk/rustdesk",
        category: "Utilities",
        description: "Fast open-source remote desktop alternative to TeamViewer and AnyDesk.",
        icon_name: "rustdesk",
    },
    AppImageCatalogItem {
        id: "bruno",
        name: "Bruno",
        repo: "usebruno/bruno",
        category: "Dev",
        description: "Fast, Git-friendly open-source API client alternative to Postman.",
        icon_name: "bruno",
    },
    AppImageCatalogItem {
        id: "beekeeper-studio",
        name: "Beekeeper Studio",
        repo: "beekeeper-studio/beekeeper-studio",
        category: "Dev",
        description: "Modern SQL editor and database manager for Postgres, MySQL, SQLite, and more.",
        icon_name: "beekeeper-studio",
    },
    AppImageCatalogItem {
        id: "jan",
        name: "Jan AI",
        repo: "janhq/jan",
        category: "Dev",
        description: "Open-source local AI assistant that runs LLMs 100% offline on your machine.",
        icon_name: "jan",
    },
    AppImageCatalogItem {
        id: "freecad",
        name: "FreeCAD",
        repo: "FreeCAD/FreeCAD",
        category: "Media",
        description: "Parametric 3D CAD modeler for engineering, product design, and 3D printing.",
        icon_name: "freecad",
    },
    AppImageCatalogItem {
        id: "orcaslicer",
        name: "OrcaSlicer",
        repo: "SoftFever/OrcaSlicer",
        category: "Media",
        description: "Feature-rich G-code slicer for modern FDM 3D printers.",
        icon_name: "orcaslicer",
    },
    AppImageCatalogItem {
        id: "audacity",
        name: "Audacity",
        repo: "audacity/audacity",
        category: "Media",
        description: "Free, open-source multi-track audio editor and recorder.",
        icon_name: "audacity",
    },
    AppImageCatalogItem {
        id: "losslesscut",
        name: "LosslessCut",
        repo: "mifi/lossless-cut",
        category: "Media",
        description: "Swiss army knife for ultra-fast lossless video and audio trimming.",
        icon_name: "losslesscut",
    },
    AppImageCatalogItem {
        id: "shotcut",
        name: "Shotcut",
        repo: "mltframework/shotcut",
        category: "Media",
        description: "Cross-platform, open-source nonlinear video editor.",
        icon_name: "shotcut",
    },
    AppImageCatalogItem {
        id: "balena-etcher",
        name: "balenaEtcher",
        repo: "balena-io/etcher",
        category: "Utilities",
        description: "Flash OS images to SD cards and USB drives safely and easily.",
        icon_name: "balena-etcher",
    },
    AppImageCatalogItem {
        id: "standard-notes",
        name: "Standard Notes",
        repo: "standardnotes/app",
        category: "Notes",
        description: "End-to-end encrypted notes app built for privacy and longevity.",
        icon_name: "standard-notes",
    },
    AppImageCatalogItem {
        id: "onlyoffice",
        name: "ONLYOFFICE Desktop",
        repo: "ONLYOFFICE/appimage-desktopeditors",
        category: "Notes",
        description: "Full office suite for documents, spreadsheets, and presentations.",
        icon_name: "onlyoffice-desktopeditors",
    },
    AppImageCatalogItem {
        id: "xenia-canary",
        name: "Xenia Canary",
        repo: "xenia-canary/xenia-canary",
        category: "Hidden Gems",
        description: "Open-source Xbox 360 emulator with native Linux AppImage builds.",
        icon_name: "xenia",
    },
    AppImageCatalogItem {
        id: "bedrock-on-linux",
        name: "BedrockOnLinux",
        repo: "Wyze3306/BedrockOnLinux",
        category: "Hidden Gems",
        description: "Run Minecraft Bedrock (Windows edition) seamlessly on Linux.",
        icon_name: "minecraft",
    },
    AppImageCatalogItem {
        id: "revpdf-editor",
        name: "RevPDF Editor",
        repo: "Pawandeep-prog/revpdf-release",
        category: "Hidden Gems",
        description: "Modern open-source PDF editor distributed directly as an AppImage.",
        icon_name: "application-pdf",
    },
    AppImageCatalogItem {
        id: "deezer-linux",
        name: "Deezer Linux",
        repo: "aunetx/deezer-linux",
        category: "Hidden Gems",
        description: "Open-source Linux desktop client for Deezer music streaming.",
        icon_name: "deezer",
    },
    AppImageCatalogItem {
        id: "moderndeck",
        name: "ModernDeck",
        repo: "dangeredwolf/ModernDeck",
        category: "Hidden Gems",
        description: "Open-source MIT-licensed multi-column TweetDeck desktop client.",
        icon_name: "moderndeck",
    },
    AppImageCatalogItem {
        id: "ghostty-appimage",
        name: "Ghostty Portable",
        repo: "pkgforge-dev/ghostty-appimage",
        category: "Hidden Gems",
        description: "Portable community AppImage build of the Ghostty GPU terminal.",
        icon_name: "ghostty",
    },
    AppImageCatalogItem {
        id: "trilium-next",
        name: "TriliumNext Notes",
        repo: "TriliumNext/Trilium",
        category: "Hidden Gems",
        description: "Open-source AGPL-3.0 hierarchical personal knowledge base.",
        icon_name: "trilium",
    },
    AppImageCatalogItem {
        id: "simplex-chat",
        name: "SimpleX Chat",
        repo: "simplex-chat/simplex-chat",
        category: "Hidden Gems",
        description: "Private open-source messenger with zero user identifiers of any kind.",
        icon_name: "simplex",
    },
    AppImageCatalogItem {
        id: "espanso",
        name: "Espanso",
        repo: "espanso/espanso",
        category: "Hidden Gems",
        description: "Cross-platform open-source text expander written in Rust.",
        icon_name: "espanso",
    },
    AppImageCatalogItem {
        id: "modrinth-app",
        name: "Modrinth App",
        repo: "modrinth/code",
        category: "Hidden Gems",
        description: "Official open-source Minecraft mod manager and launcher by Modrinth.",
        icon_name: "modrinth",
    },
    AppImageCatalogItem {
        id: "cinny-desktop",
        name: "Cinny Desktop",
        repo: "cinnyapp/cinny-desktop",
        category: "Hidden Gems",
        description: "Clean, elegant open-source Matrix chat desktop client.",
        icon_name: "cinny",
    },
    AppImageCatalogItem {
        id: "session-desktop",
        name: "Session",
        repo: "session-foundation/session-desktop",
        category: "Hidden Gems",
        description: "Onion-routed private messenger requiring no phone number or email.",
        icon_name: "session",
    },
];

pub fn catalog_items() -> &'static [AppImageCatalogItem] {
    APPIMAGE_CATALOG
}

pub fn lookup_catalog_repo(id: &str) -> Option<&'static str> {
    let lower = id.to_lowercase();
    APPIMAGE_CATALOG
        .iter()
        .find(|item| item.id == lower || item.repo.to_lowercase() == lower)
        .map(|item| item.repo)
}

pub fn catalog_summaries(category_filter: Option<&str>) -> Vec<PackageSummary> {
    let installed = load_registry();
    APPIMAGE_CATALOG
        .iter()
        .filter(|item| {
            category_filter
                .map(|c| c == "All" || item.category.eq_ignore_ascii_case(c))
                .unwrap_or(true)
        })
        .map(|item| {
            let matched = installed.iter().find(|e| {
                e.id == item.id
                    || e.github_repo
                        .as_deref()
                        .map(|r| r.eq_ignore_ascii_case(item.repo))
                        .unwrap_or(false)
            });
            if let Some(entry) = matched {
                entry_to_summary(entry)
            } else {
                PackageSummary {
                    id: item.id.to_string(),
                    name: item.name.to_string(),
                    version: "GitHub".to_string(),
                    description: item.description.to_string(),
                    source: PackageSource::AppImage,
                    installed: false,
                    installed_version: None,
                    votes: None,
                    popularity: None,
                    out_of_date: None,
                    icon_hint: Some(item.icon_name.to_string()),
                }
            }
        })
        .collect()
}

pub fn list_installed_appimages() -> Vec<PackageSummary> {
    load_registry().iter().map(entry_to_summary).collect()
}

pub fn get_appimage_detail(id: &str) -> Result<PackageDetail, StoreError> {
    if let Some(entry) = load_registry().into_iter().find(|e| e.id == id) {
        return Ok(entry_to_detail(&entry));
    }
    if let Some(item) = APPIMAGE_CATALOG
        .iter()
        .find(|i| i.id == id || i.repo.eq_ignore_ascii_case(id))
    {
        return Ok(PackageDetail {
            summary: PackageSummary {
                id: item.id.to_string(),
                name: item.name.to_string(),
                version: "GitHub Latest".to_string(),
                description: item.description.to_string(),
                source: PackageSource::AppImage,
                installed: false,
                installed_version: None,
                votes: None,
                popularity: None,
                out_of_date: None,
                icon_hint: Some(item.icon_name.to_string()),
            },
            package_base: None,
            url: Some(format!("https://github.com/{}", item.repo)),
            maintainer: Some(item.repo.to_string()),
            licenses: Vec::new(),
            depends: Vec::new(),
            make_depends: Vec::new(),
            opt_depends: Vec::new(),
            permissions: Vec::new(),
            installed_size: None,
            download_size: None,
            screenshots: Vec::new(),
            appimage: None,
            can_launch: false,
        });
    }
    Err(StoreError::NotFound(id.to_string()))
}

pub fn build_desktop_content(entry: &AppImageEntry) -> String {
    let clean_name = xdg::sanitize_desktop_value(&entry.name);
    let clean_env = xdg::sanitize_desktop_value(&entry.env_vars);
    let clean_args = xdg::sanitize_desktop_value(&entry.exec_args);
    let escaped_path = xdg::escape_desktop_exec_path(&entry.file_path);

    let exec_cmd = if clean_env.is_empty() {
        if clean_args.is_empty() {
            format!("{escaped_path} %U")
        } else {
            format!("{escaped_path} {clean_args} %U")
        }
    } else if clean_args.is_empty() {
        format!("env {clean_env} {escaped_path} %U")
    } else {
        format!("env {clean_env} {escaped_path} {clean_args} %U")
    };

    let icon = entry
        .icon_path
        .as_deref()
        .map(xdg::sanitize_desktop_value)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "application-x-executable".to_string());
    let clean_cats = xdg::sanitize_desktop_value(&entry.categories);
    let cats = if clean_cats.is_empty() {
        "Utility;".to_string()
    } else if clean_cats.ends_with(';') {
        clean_cats
    } else {
        format!("{clean_cats};")
    };
    let clean_comment = xdg::sanitize_desktop_value(&entry.comment);
    let comment = if clean_comment.is_empty() {
        format!("{clean_name} (AppImage)")
    } else {
        clean_comment
    };

    format!(
        "[Desktop Entry]\nType=Application\nName={clean_name}\nComment={comment}\nExec={exec_cmd}\nIcon={icon}\nTerminal=false\nCategories={cats}\nX-AppImage-Managed-By=Imperium-Arcore\n"
    )
}

fn refresh_desktop_db() {
    let _ = std::process::Command::new("update-desktop-database")
        .arg(applications_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

struct ExtractedMeta {
    name: Option<String>,
    comment: Option<String>,
    categories: Option<String>,
    icon_path: Option<String>,
}

fn find_squashfs_offset(path: &Path) -> Option<u64> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut buf = vec![0u8; 2 * 1024 * 1024];
    let n = file.read(&mut buf).ok()?;
    let data = &buf[..n];
    if data.len() < 4096 || &data[0..4] != b"\x7fELF" {
        return None;
    }
    let start = 4096usize;
    data[start..]
        .windows(4)
        .position(|w| w == b"hsqs")
        .map(|pos| (start + pos) as u64)
}

async fn extract_appimage_metadata(appimage_path: &Path, id: &str) -> ExtractedMeta {
    let mut meta = ExtractedMeta {
        name: None,
        comment: None,
        categories: None,
        icon_path: None,
    };

    let Some(offset) = find_squashfs_offset(appimage_path) else {
        return meta;
    };

    let Ok(base) = xdg::private_runtime_dir() else {
        return meta;
    };
    let seq = EXTRACT_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = base.join(format!("extract-{id}-{}-{seq}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    if std::fs::create_dir_all(&tmp).is_err() {
        return meta;
    }
    let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o700));

    let root = tmp.join("squashfs-root");
    let extract_res = tokio::time::timeout(
        Duration::from_secs(15),
        Command::new("unsquashfs")
            .arg("-o")
            .arg(offset.to_string())
            .arg("-d")
            .arg(&root)
            .arg("-no-progress")
            .arg(appimage_path)
            .arg("*.desktop")
            .arg(".DirIcon")
            .arg("*.png")
            .arg("*.svg")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status(),
    )
    .await;

    if extract_res.is_ok() && root.is_dir() {
        if let Ok(entries) = std::fs::read_dir(&root) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) == Some("desktop") {
                    if let Ok(content) = std::fs::read_to_string(&p) {
                        let mut in_entry = false;
                        for line in content.lines() {
                            let l = line.trim();
                            if l.starts_with('[') {
                                in_entry = l == "[Desktop Entry]";
                                continue;
                            }
                            if !in_entry {
                                continue;
                            }
                            if let Some(v) = l.strip_prefix("Name=") {
                                let clean = xdg::sanitize_desktop_value(v);
                                if meta.name.is_none() && !clean.is_empty() {
                                    meta.name = Some(clean);
                                }
                            } else if let Some(v) = l.strip_prefix("Comment=") {
                                let clean = xdg::sanitize_desktop_value(v);
                                if meta.comment.is_none() && !clean.is_empty() {
                                    meta.comment = Some(clean);
                                }
                            } else if let Some(v) = l.strip_prefix("Categories=") {
                                let clean = xdg::sanitize_desktop_value(v);
                                if meta.categories.is_none() && !clean.is_empty() {
                                    meta.categories = Some(clean);
                                }
                            }
                        }
                    }
                    break;
                }
            }
        }

        let icon_candidate = find_extracted_icon(&root);
        if let Some(src_icon) = icon_candidate {
            let ext = src_icon
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .filter(|s| matches!(s.as_str(), "png" | "svg"))
                .unwrap_or_else(|| "png".to_string());
            let icons_dir = appimage_icons_dir();
            if std::fs::create_dir_all(&icons_dir).is_ok() {
                let dest_icon = icons_dir.join(format!("{id}.{ext}"));
                if std::fs::copy(&src_icon, &dest_icon).is_ok() {
                    meta.icon_path = Some(dest_icon.to_string_lossy().into_owned());
                }
            }
        }
    }

    let _ = std::fs::remove_dir_all(&tmp);
    meta
}

fn find_extracted_icon(root: &Path) -> Option<PathBuf> {
    let canon_root = std::fs::canonicalize(root).ok()?;
    let dir_icon = root.join(".DirIcon");
    if dir_icon.exists() {
        if let Ok(resolved) = std::fs::canonicalize(&dir_icon) {
            if resolved.starts_with(&canon_root) && resolved.is_file() {
                return Some(resolved);
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            let p = entry.path();
            if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                if matches!(ext.to_ascii_lowercase().as_str(), "png" | "svg") {
                    if let Ok(resolved) = std::fs::canonicalize(&p) {
                        if resolved.starts_with(&canon_root) && resolved.is_file() {
                            return Some(resolved);
                        }
                    }
                }
            }
        }
    }
    None
}

pub async fn import_local_appimage(
    src_path: &Path,
    dest_dir: &Path,
    custom_name: Option<&str>,
    github_repo: Option<String>,
    version: Option<String>,
    preserve_existing: Option<&AppImageEntry>,
) -> Result<AppImageEntry, StoreError> {
    if !src_path.is_file() {
        return Err(StoreError::AppImage(format!(
            "File not found: {}",
            src_path.display()
        )));
    }

    std::fs::create_dir_all(dest_dir)?;
    std::fs::create_dir_all(applications_dir())?;

    let file_name = src_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| StoreError::AppImage("Invalid AppImage filename".into()))?;
    let stem = src_path
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or("appimage");

    let dest_path = if src_path.parent() == Some(dest_dir) {
        src_path.to_path_buf()
    } else {
        let target = dest_dir.join(file_name);
        std::fs::copy(src_path, &target)?;
        target
    };

    let mut perms = std::fs::metadata(&dest_path)?.permissions();
    perms.set_mode(perms.mode() | 0o111);
    std::fs::set_permissions(&dest_path, perms)?;

    let provisional_id = preserve_existing
        .map(|e| e.id.clone())
        .unwrap_or_else(|| slugify_id(custom_name.unwrap_or(stem)));
    let id = if provisional_id.is_empty() {
        "appimage".to_string()
    } else {
        provisional_id
    };

    let meta = extract_appimage_metadata(&dest_path, &id).await;
    let display_name = preserve_existing
        .map(|e| e.name.clone())
        .or_else(|| custom_name.map(|s| s.to_string()))
        .or(meta.name)
        .unwrap_or_else(|| stem.to_string());

    let desktop_path = applications_dir().join(format!("imperium-appimage-{id}.desktop"));

    let entry = AppImageEntry {
        id: id.clone(),
        name: display_name,
        file_path: dest_path.to_string_lossy().into_owned(),
        icon_path: meta
            .icon_path
            .or_else(|| preserve_existing.and_then(|e| e.icon_path.clone())),
        desktop_path: desktop_path.to_string_lossy().into_owned(),
        exec_args: preserve_existing
            .map(|e| e.exec_args.clone())
            .unwrap_or_default(),
        env_vars: preserve_existing
            .map(|e| e.env_vars.clone())
            .unwrap_or_default(),
        categories: preserve_existing
            .map(|e| e.categories.clone())
            .or(meta.categories)
            .unwrap_or_else(|| "Utility;".to_string()),
        github_repo: github_repo
            .or_else(|| preserve_existing.and_then(|e| e.github_repo.clone())),
        version: version
            .or_else(|| preserve_existing.map(|e| e.version.clone()))
            .unwrap_or_else(|| "local".to_string()),
        comment: preserve_existing
            .map(|e| e.comment.clone())
            .filter(|s| !s.is_empty())
            .or(meta.comment)
            .unwrap_or_default(),
    };

    xdg::atomic_write(&desktop_path, build_desktop_content(&entry).as_bytes())?;
    refresh_desktop_db();

    {
        let _guard = REGISTRY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = load_registry();
        if let Some(pos) = entries.iter().position(|e| e.id == entry.id) {
            let old_file = entries[pos].file_path.clone();
            if old_file != entry.file_path {
                let _ = std::fs::remove_file(&old_file);
            }
            entries[pos] = entry.clone();
        } else {
            entries.push(entry.clone());
        }
        entries.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        save_registry(&entries)?;
    }

    Ok(entry)
}

pub fn update_appimage_entry(updated: AppImageEntry) -> Result<AppImageEntry, StoreError> {
    xdg::atomic_write(
        Path::new(&updated.desktop_path),
        build_desktop_content(&updated).as_bytes(),
    )?;
    refresh_desktop_db();

    {
        let _guard = REGISTRY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = load_registry();
        if let Some(pos) = entries.iter().position(|e| e.id == updated.id) {
            entries[pos] = updated.clone();
        } else {
            entries.push(updated.clone());
        }
        save_registry(&entries)?;
    }
    Ok(updated)
}

pub fn remove_appimage(id: &str) -> Result<(), StoreError> {
    let entry = {
        let _guard = REGISTRY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = load_registry();
        let Some(pos) = entries.iter().position(|e| e.id == id) else {
            return Err(StoreError::NotFound(id.to_string()));
        };
        let entry = entries.remove(pos);
        save_registry(&entries)?;
        entry
    };

    let _ = std::fs::remove_file(&entry.file_path);
    let _ = std::fs::remove_file(&entry.desktop_path);
    if let Some(ref icon) = entry.icon_path {
        let _ = std::fs::remove_file(icon);
    }
    refresh_desktop_db();
    Ok(())
}

pub fn launch_appimage(entry: &AppImageEntry) -> Result<(), StoreError> {
    let mut cmd = std::process::Command::new(&entry.file_path);
    for pair in entry.env_vars.split_whitespace() {
        if let Some((k, v)) = pair.split_once('=') {
            cmd.env(k, v);
        }
    }
    for arg in entry.exec_args.split_whitespace() {
        cmd.arg(arg);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(())
}

#[derive(Debug, Clone, Deserialize)]
struct GitHubReleaseDto {
    tag_name: String,
    #[serde(default)]
    assets: Vec<GitHubAssetDto>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GitHubAssetDto {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Debug, Clone)]
pub struct GitHubAppImageRelease {
    pub repo: String,
    pub tag: String,
    pub asset_name: String,
    pub download_url: String,
    pub size: u64,
}

pub fn select_best_appimage_asset(assets: &[GitHubAssetDto]) -> Option<&GitHubAssetDto> {
    let appimages: Vec<&GitHubAssetDto> = assets
        .iter()
        .filter(|a| {
            let lower = a.name.to_ascii_lowercase();
            lower.ends_with(".appimage") && !lower.contains(".zsync")
        })
        .collect();

    if appimages.is_empty() {
        return None;
    }

    if let Some(best) = appimages.iter().find(|a| {
        let l = a.name.to_ascii_lowercase();
        (l.contains("x86_64") || l.contains("amd64") || l.contains("x64"))
            && !l.contains("arm")
            && !l.contains("aarch64")
    }) {
        return Some(*best);
    }

    appimages
        .iter()
        .find(|a| {
            let l = a.name.to_ascii_lowercase();
            !l.contains("arm") && !l.contains("aarch64") && !l.contains("i386")
        })
        .copied()
        .or_else(|| appimages.first().copied())
}

pub async fn fetch_latest_github_appimage(repo_input: &str) -> Result<GitHubAppImageRelease, StoreError> {
    let repo = normalize_github_repo(repo_input)
        .ok_or_else(|| StoreError::GitHub(format!("Invalid GitHub repository: {repo_input}")))?;
    let cache = GITHUB_RELEASE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some((ts, cached)) = guard.get(&repo) {
            if ts.elapsed() < GITHUB_CACHE_TTL {
                return Ok(cached.clone());
            }
        }
    }

    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let mut req = github_http().get(&url);
    if let Ok(token) = std::env::var("GITHUB_TOKEN") {
        let trimmed = token.trim();
        if !trimmed.is_empty() {
            req = req.bearer_auth(trimmed);
        }
    }
    let resp = req.send().await?;
    if !resp.status().is_success() {
        return Err(StoreError::GitHub(format!(
            "GitHub API returned {} for {repo}",
            resp.status()
        )));
    }
    let release: GitHubReleaseDto = resp.json().await?;
    let asset = select_best_appimage_asset(&release.assets).ok_or_else(|| {
        StoreError::GitHub(format!(
            "No .AppImage asset found in latest release ({}) of {repo}",
            release.tag_name
        ))
    })?;

    let result = GitHubAppImageRelease {
        repo: repo.clone(),
        tag: release.tag_name,
        asset_name: asset.name.clone(),
        download_url: asset.browser_download_url.clone(),
        size: asset.size,
    };
    if let Ok(mut guard) = cache.lock() {
        guard.insert(repo, (Instant::now(), result.clone()));
    }
    Ok(result)
}

pub async fn check_appimage_updates() -> Result<Vec<UpdateItem>, StoreError> {
    let entries = load_registry();
    let mut set = tokio::task::JoinSet::new();
    let mut iter = entries.into_iter().filter(|e| e.github_repo.is_some());
    let mut updates = Vec::new();

    for _ in 0..4 {
        if let Some(entry) = iter.next() {
            set.spawn(async move {
                let repo = entry.github_repo.clone().unwrap_or_default();
                let rel = fetch_latest_github_appimage(&repo).await.ok()?;
                if !rel.tag.is_empty() && rel.tag != entry.version {
                    Some(UpdateItem {
                        id: entry.id,
                        name: entry.name,
                        old_version: entry.version,
                        new_version: rel.tag,
                        source: PackageSource::AppImage,
                    })
                } else {
                    None
                }
            });
        }
    }

    while let Some(res) = set.join_next().await {
        if let Ok(Some(item)) = res {
            updates.push(item);
        }
        if let Some(entry) = iter.next() {
            set.spawn(async move {
                let repo = entry.github_repo.clone().unwrap_or_default();
                let rel = fetch_latest_github_appimage(&repo).await.ok()?;
                if !rel.tag.is_empty() && rel.tag != entry.version {
                    Some(UpdateItem {
                        id: entry.id,
                        name: entry.name,
                        old_version: entry.version,
                        new_version: rel.tag,
                        source: PackageSource::AppImage,
                    })
                } else {
                    None
                }
            });
        }
    }

    Ok(updates)
}

pub async fn download_and_integrate_github_appimage<F>(
    repo_input: &str,
    dest_dir: &Path,
    existing: Option<&AppImageEntry>,
    on_log: F,
) -> Result<AppImageEntry, StoreError>
where
    F: Fn(String),
{
    on_log(format!("Querying GitHub latest release for {repo_input}..."));
    let rel = fetch_latest_github_appimage(repo_input).await?;
    let safe_asset = Path::new(&rel.asset_name)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| xdg::is_safe_filename(n))
        .ok_or_else(|| StoreError::GitHub(format!("Unsafe asset filename: {}", rel.asset_name)))?
        .to_string();

    on_log(format!(
        "Found {} ({}, {:.1} MiB)",
        safe_asset,
        rel.tag,
        rel.size as f64 / (1024.0 * 1024.0)
    ));

    std::fs::create_dir_all(dest_dir)?;
    let tmp_path = dest_dir.join(format!(".{safe_asset}.part"));
    let final_path = dest_dir.join(&safe_asset);

    let mut resp = github_http()
        .get(&rel.download_url)
        .send()
        .await?
        .error_for_status()?;

    let mut file = tokio::fs::File::create(&tmp_path).await?;
    let mut downloaded: u64 = 0;
    let mut last_logged_mb: u64 = 0;

    while let Some(chunk) = resp.chunk().await? {
        file.write_all(&chunk).await?;
        downloaded += chunk.len() as u64;
        let mb = downloaded / (5 * 1024 * 1024);
        if mb > last_logged_mb {
            last_logged_mb = mb;
            on_log(format!(
                "Downloaded {:.1} MiB...",
                downloaded as f64 / (1024.0 * 1024.0)
            ));
        }
    }
    file.flush().await?;
    drop(file);

    tokio::fs::rename(&tmp_path, &final_path).await?;
    on_log("Extracting icon & integrating into desktop menu...".to_string());

    let repo_short = rel.repo.split('/').nth(1).map(|s| s.to_string());
    let entry = import_local_appimage(
        &final_path,
        dest_dir,
        repo_short.as_deref(),
        Some(rel.repo),
        Some(rel.tag),
        existing,
    )
    .await?;

    on_log(format!("Integrated {} into {}", entry.name, entry.desktop_path));
    Ok(entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_github_repo() {
        assert_eq!(
            normalize_github_repo("obsidianmd/obsidian-releases"),
            Some("obsidianmd/obsidian-releases".into())
        );
        assert_eq!(
            normalize_github_repo("https://github.com/localsend/localsend/releases"),
            Some("localsend/localsend".into())
        );
        assert_eq!(normalize_github_repo("invalid"), None);
    }

    #[test]
    fn test_select_best_appimage_asset() {
        let assets = vec![
            GitHubAssetDto {
                name: "app-arm64.AppImage".into(),
                browser_download_url: "u1".into(),
                size: 10,
            },
            GitHubAssetDto {
                name: "app-x86_64.AppImage".into(),
                browser_download_url: "u2".into(),
                size: 20,
            },
            GitHubAssetDto {
                name: "app-x86_64.AppImage.zsync".into(),
                browser_download_url: "u3".into(),
                size: 1,
            },
        ];
        let best = select_best_appimage_asset(&assets).unwrap();
        assert_eq!(best.name, "app-x86_64.AppImage");
    }

    #[test]
    fn test_build_desktop_content_with_env_and_args() {
        let entry = AppImageEntry {
            id: "obsidian".into(),
            name: "Obsidian".into(),
            file_path: "/home/user/Applications/Obsidian.AppImage".into(),
            icon_path: Some("/home/user/.local/share/imperium-arcore/icons/obsidian.png".into()),
            desktop_path: "/home/user/.local/share/applications/imperium-appimage-obsidian.desktop"
                .into(),
            exec_args: "--ozone-platform=wayland".into(),
            env_vars: "ELECTRON_OZONE_PLATFORM_HINT=auto".into(),
            categories: "Office".into(),
            github_repo: Some("obsidianmd/obsidian-releases".into()),
            version: "v1.8.0".into(),
            comment: "Notes".into(),
        };
        let desktop = build_desktop_content(&entry);
        assert!(desktop.contains("Name=Obsidian"));
        assert!(desktop.contains("Exec=env ELECTRON_OZONE_PLATFORM_HINT=auto \"/home/user/Applications/Obsidian.AppImage\" --ozone-platform=wayland %U"));
        assert!(desktop.contains("Categories=Office;"));
    }
}

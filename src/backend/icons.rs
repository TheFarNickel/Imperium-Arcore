use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use tokio::sync::Semaphore;

const PAPIRUS_RAW_BASE: &str =
    "https://raw.githubusercontent.com/PapirusDevelopmentTeam/papirus-icon-theme/master/Papirus/64x64/apps";

pub fn icon_cache_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("imperium-arcore/icons");
        }
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".cache/imperium-arcore/icons")
}

fn sanitize_key(key: &str) -> String {
    key.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub fn cached_icon_path(key: &str, ext: &str) -> PathBuf {
    icon_cache_dir().join(format!("{}.{}", sanitize_key(key), ext))
}

pub fn find_cached_icon(key: &str) -> Option<PathBuf> {
    for ext in ["png", "svg"] {
        let p = cached_icon_path(key, ext);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub fn desktop_icon_map() -> &'static HashMap<String, String> {
    static MAP: OnceLock<HashMap<String, String>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut map = HashMap::new();
        let mut dirs = vec![
            PathBuf::from("/usr/share/applications"),
            PathBuf::from("/var/lib/flatpak/exports/share/applications"),
        ];
        if let Some(home) = std::env::var_os("HOME") {
            let h = PathBuf::from(home);
            dirs.push(h.join(".local/share/applications"));
            dirs.push(h.join(".local/share/flatpak/exports/share/applications"));
        }

        for dir in dirs {
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                    continue;
                }
                let Ok(content) = std::fs::read_to_string(&path) else {
                    continue;
                };
                let mut in_entry = false;
                let mut icon = None;
                let mut name = None;
                for line in content.lines() {
                    let line = line.trim();
                    if line.starts_with('[') {
                        in_entry = line == "[Desktop Entry]";
                        continue;
                    }
                    if !in_entry {
                        continue;
                    }
                    if let Some(v) = line.strip_prefix("Icon=") {
                        icon = Some(v.trim().to_string());
                    } else if let Some(v) = line.strip_prefix("Name=") {
                        name = Some(v.trim().to_lowercase());
                    }
                }
                if let Some(icon_val) = icon {
                    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                        map.entry(stem.to_lowercase())
                            .or_insert_with(|| icon_val.clone());
                    }
                    if let Some(n) = name {
                        map.entry(n).or_insert(icon_val);
                    }
                }
            }
        }
        map
    })
}

pub fn icon_candidates(pkg_name: &str) -> Vec<String> {
    let lower = pkg_name.to_lowercase();
    let mut out = Vec::new();
    let mut push_unique = |s: String| {
        if !s.is_empty() && !out.contains(&s) {
            out.push(s);
        }
    };

    push_unique(lower.clone());

    let mut stripped = lower.clone();
    for suffix in [
        "-bin",
        "-git",
        "-appimage",
        "-nightly",
        "-beta",
        "-avx2",
        "-desktop",
        "-wayland",
        "-gtk",
        "-qt",
        "-fresh",
        "-still",
    ] {
        if let Some(s) = stripped.strip_suffix(suffix) {
            stripped = s.to_string();
            push_unique(stripped.clone());
        }
    }

    let aliases: &[(&str, &[&str])] = &[
        ("visual-studio-code", &["visual-studio-code", "vscode", "code"]),
        ("code", &["visual-studio-code", "vscode", "code"]),
        ("obs-studio", &["com.obsproject.Studio", "obs", "obs-studio"]),
        ("telegram", &["telegram", "org.telegram.desktop", "telegram-desktop"]),
        ("zen-browser", &["zen-browser", "zen", "app.zen_browser.zen"]),
        ("brave", &["brave-browser", "brave", "brave-desktop"]),
        ("neovim", &["nvim", "neovim"]),
        ("libreoffice", &["libreoffice-startcenter", "libreoffice-writer"]),
        ("localsend", &["localsend", "org.localsend.localsend_app"]),
        ("spotify", &["spotify", "spotify-client"]),
        ("discord", &["discord", "com.discordapp.Discord"]),
        ("bitwarden", &["bitwarden", "com.bitwarden.desktop"]),
        ("steam", &["steam", "steam-launcher"]),
        ("zed", &["zed", "dev.zed.Zed"]),
        ("ghostty", &["com.mitchellh.ghostty", "ghostty"]),
        ("alacritty", &["Alacritty", "alacritty"]),
        ("timeshift", &["timeshift"]),
        ("btop", &["btop", "utilities-system-monitor"]),
        ("fastfetch", &["utilities-terminal"]),
    ];

    for (key, vals) in aliases {
        if lower == *key || stripped == *key {
            for v in *vals {
                push_unique((*v).to_string());
            }
        }
    }

    let dmap = desktop_icon_map();
    if let Some(icon) = dmap.get(&lower).or_else(|| dmap.get(&stripped)) {
        push_unique(icon.clone());
    }

    out
}

pub fn build_local_icon_index() -> HashMap<String, PathBuf> {
    let mut map = HashMap::new();

    scan_icon_dir(&icon_cache_dir(), &mut map);
    scan_icon_dir(&crate::backend::appimage::appimage_icons_dir(), &mut map);

    let mut theme_roots = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        let h = PathBuf::from(home);
        collect_theme_dirs(&h.join(".local/share/icons"), &mut theme_roots);
        collect_theme_dirs(
            &h.join(".local/share/flatpak/exports/share/icons"),
            &mut theme_roots,
        );
    }
    collect_theme_dirs(
        Path::new("/var/lib/flatpak/exports/share/icons"),
        &mut theme_roots,
    );
    collect_theme_dirs(Path::new("/usr/share/icons"), &mut theme_roots);

    let subdirs = [
        "64x64/apps",
        "128x128/apps",
        "256x256/apps",
        "48x48/apps",
        "scalable/apps",
        "apps/64",
        "apps/48",
        "apps/scalable",
    ];

    for root in theme_roots {
        for sub in subdirs {
            scan_icon_dir(&root.join(sub), &mut map);
        }
    }

    scan_icon_dir(Path::new("/usr/share/pixmaps"), &mut map);
    map
}

fn collect_theme_dirs(base: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(base) else {
        return;
    };
    let mut preferred = Vec::new();
    let mut others = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if name.starts_with("papirus") || name == "hicolor" || name.starts_with("breeze") {
            preferred.push(path);
        } else {
            others.push(path);
        }
    }
    preferred.sort();
    others.sort();
    out.extend(preferred);
    out.extend(others);
}

fn scan_icon_dir(dir: &Path, map: &mut HashMap<String, PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !matches!(ext.to_ascii_lowercase().as_str(), "png" | "svg") {
            continue;
        }
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            map.entry(stem.to_lowercase()).or_insert(path);
        }
    }
}

fn remote_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .pool_max_idle_per_host(6)
            .user_agent("imperium-arcore/0.1")
            .build()
            .expect("failed to build icon HTTP client")
    })
}

fn remote_fetch_semaphore() -> &'static Semaphore {
    static SEM: OnceLock<Semaphore> = OnceLock::new();
    SEM.get_or_init(|| Semaphore::new(6))
}

fn failed_remote_icons() -> &'static Mutex<HashSet<String>> {
    static FAILED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    FAILED.get_or_init(|| Mutex::new(HashSet::new()))
}

pub fn should_skip_remote_icon(pkg_id: &str, icon_hint: Option<&str>) -> bool {
    if let Some(hint) = icon_hint {
        if hint.starts_with("https://") || hint.starts_with("http://") {
            return false;
        }
    }
    let lower = pkg_id.to_lowercase();
    if let Ok(guard) = failed_remote_icons().lock() {
        if guard.contains(&lower) {
            return true;
        }
    }
    const SKIP_PREFIXES: &[&str] = &[
        "lib",
        "python-",
        "python2-",
        "perl-",
        "ruby-",
        "haskell-",
        "mingw-",
        "gst-",
        "ttf-",
        "otf-",
        "noto-fonts",
        "xorg-",
        "xcb-",
        "vulkan-",
        "mesa-",
        "linux-",
        "gcc-",
        "glibc",
        "systemd-",
        "kf5-",
        "kf6-",
        "qt5-",
        "qt6-",
        "kio-",
        "plasma-",
        "texlive-",
        "r-",
        "php-",
        "lua-",
        "go-",
        "rust-",
    ];
    SKIP_PREFIXES.iter().any(|p| lower.starts_with(p))
}

pub async fn fetch_remote_icon(pkg_id: &str, icon_hint: Option<&str>) -> Option<PathBuf> {
    if let Some(existing) = find_cached_icon(pkg_id) {
        return Some(existing);
    }

    if should_skip_remote_icon(pkg_id, icon_hint) {
        return None;
    }

    let _permit = remote_fetch_semaphore().acquire().await.ok()?;

    if let Some(existing) = find_cached_icon(pkg_id) {
        return Some(existing);
    }

    if let Some(hint) = icon_hint {
        if Path::new(hint).is_file() {
            return Some(PathBuf::from(hint));
        }
        if hint.starts_with("https://") || hint.starts_with("http://") {
            let ext = if hint.ends_with(".svg") { "svg" } else { "png" };
            let target = cached_icon_path(pkg_id, ext);
            if let Ok(resp) = remote_http_client().get(hint).send().await {
                if resp.status().is_success() {
                    if let Ok(bytes) = resp.bytes().await {
                        if !bytes.is_empty() {
                            if let Some(parent) = target.parent() {
                                let _ = std::fs::create_dir_all(parent);
                            }
                            if std::fs::write(&target, &bytes).is_ok() {
                                return Some(target);
                            }
                        }
                    }
                }
            }
        }
    }

    let target = cached_icon_path(pkg_id, "svg");
    let client = remote_http_client();
    for cand in icon_candidates(pkg_id).into_iter().take(4) {
        if cand.contains('/') {
            continue;
        }
        let url = format!(
            "{PAPIRUS_RAW_BASE}/{}.svg",
            urlencoding::encode(&cand.to_lowercase())
        );
        let Ok(resp) = client.get(&url).send().await else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(bytes) = resp.bytes().await else {
            continue;
        };
        if bytes.is_empty() || !bytes.starts_with(b"<") {
            continue;
        }
        if let Some(parent) = target.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if std::fs::write(&target, &bytes).is_ok() {
            return Some(target);
        }
    }

    if let Ok(mut guard) = failed_remote_icons().lock() {
        guard.insert(pkg_id.to_lowercase());
    }

    None
}

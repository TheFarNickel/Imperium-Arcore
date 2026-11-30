use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use crate::backend::aur::AurClient;
use crate::backend::flatpak;
use crate::backend::pacman;
use crate::model::{PackageSummary, SourceFilter};

fn page_cache() -> &'static Mutex<HashMap<String, (Vec<PackageSummary>, bool)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (Vec<PackageSummary>, bool)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn clear_page_cache() {
    if let Ok(mut guard) = page_cache().lock() {
        guard.clear();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    All,
    Browsers,
    Development,
    Gaming,
    Media,
    ChatOffice,
    Utilities,
}

impl Category {
    pub const ALL: &'static [Category] = &[
        Category::All,
        Category::Browsers,
        Category::Development,
        Category::Gaming,
        Category::Media,
        Category::ChatOffice,
        Category::Utilities,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::All => "All",
            Category::Browsers => "Browsers",
            Category::Development => "Dev",
            Category::Gaming => "Gaming",
            Category::Media => "Media",
            Category::ChatOffice => "Chat & Office",
            Category::Utilities => "Utilities",
        }
    }
}

struct CuratedPage {
    official: &'static [&'static str],
    aur: &'static [&'static str],
    flatpak_query: &'static str,
}

const ALL_CURATED: &[CuratedPage] = &[
    CuratedPage {
        official: &[
            "firefox",
            "vlc",
            "gimp",
            "blender",
            "obs-studio",
            "discord",
            "neovim",
            "zed",
            "ghostty",
            "obsidian",
            "bitwarden",
            "steam",
            "btop",
        ],
        aur: &[
            "zen-browser-bin",
            "visual-studio-code-bin",
            "brave-bin",
            "spotify",
            "localsend-bin",
            "google-chrome",
        ],
        flatpak_query: "browser",
    },
    CuratedPage {
        official: &[
            "alacritty",
            "kitty",
            "wezterm",
            "tmux",
            "starship",
            "ripgrep",
            "fd",
            "bat",
            "lazygit",
            "docker",
            "podman",
            "dbeaver",
            "helix",
            "gparted",
        ],
        aur: &[
            "cursor-bin",
            "postman-bin",
            "insomnia-bin",
            "jetbrains-toolbox",
            "timeshift",
        ],
        flatpak_query: "editor",
    },
    CuratedPage {
        official: &[
            "inkscape",
            "krita",
            "kdenlive",
            "audacity",
            "mpv",
            "handbrake",
            "darktable",
            "shotcut",
            "easyeffects",
        ],
        aur: &["figma-linux-bin", "stremio", "freetube-bin", "pinta"],
        flatpak_query: "video",
    },
    CuratedPage {
        official: &[
            "telegram-desktop",
            "signal-desktop",
            "thunderbird",
            "libreoffice-fresh",
            "calibre",
            "okular",
            "foliate",
            "syncthing",
        ],
        aur: &[
            "slack-desktop",
            "onlyoffice-bin",
            "anki-bin",
            "zotero-bin",
            "logseq-desktop-bin",
        ],
        flatpak_query: "office",
    },
    CuratedPage {
        official: &[
            "lutris",
            "mangohud",
            "gamemode",
            "retroarch",
            "dolphin-emu",
            "wine",
            "goverlay",
        ],
        aur: &[
            "heroic-games-launcher-bin",
            "bottles",
            "protonup-qt",
            "prismlauncher",
            "rpcs3-bin",
        ],
        flatpak_query: "game",
    },
];

const BROWSERS_CURATED: &[CuratedPage] = &[CuratedPage {
    official: &["firefox", "chromium", "vivaldi", "epiphany", "falkon", "qutebrowser"],
    aur: &[
        "zen-browser-bin",
        "brave-bin",
        "google-chrome",
        "librewolf-bin",
        "floorp-bin",
        "waterfox-bin",
    ],
    flatpak_query: "web browser",
}];

const DEV_CURATED: &[CuratedPage] = &[CuratedPage {
    official: &[
        "neovim",
        "zed",
        "ghostty",
        "alacritty",
        "kitty",
        "wezterm",
        "tmux",
        "helix",
        "lazygit",
        "docker",
        "dbeaver",
    ],
    aur: &[
        "visual-studio-code-bin",
        "cursor-bin",
        "postman-bin",
        "insomnia-bin",
        "jetbrains-toolbox",
    ],
    flatpak_query: "developer ide",
}];

const GAMING_CURATED: &[CuratedPage] = &[CuratedPage {
    official: &[
        "steam",
        "lutris",
        "mangohud",
        "gamemode",
        "retroarch",
        "dolphin-emu",
        "wine",
        "goverlay",
    ],
    aur: &[
        "heroic-games-launcher-bin",
        "bottles",
        "protonup-qt",
        "prismlauncher",
        "rpcs3-bin",
    ],
    flatpak_query: "gaming emulator",
}];

const MEDIA_CURATED: &[CuratedPage] = &[CuratedPage {
    official: &[
        "vlc",
        "obs-studio",
        "gimp",
        "blender",
        "inkscape",
        "krita",
        "kdenlive",
        "audacity",
        "mpv",
        "darktable",
    ],
    aur: &["spotify", "figma-linux-bin", "stremio", "freetube-bin"],
    flatpak_query: "audio video",
}];

const CHAT_OFFICE_CURATED: &[CuratedPage] = &[CuratedPage {
    official: &[
        "discord",
        "telegram-desktop",
        "signal-desktop",
        "thunderbird",
        "obsidian",
        "libreoffice-fresh",
        "calibre",
        "okular",
    ],
    aur: &[
        "slack-desktop",
        "onlyoffice-bin",
        "anki-bin",
        "zotero-bin",
        "vesktop-bin",
    ],
    flatpak_query: "chat notes",
}];

const UTILITIES_CURATED: &[CuratedPage] = &[CuratedPage {
    official: &[
        "bitwarden",
        "btop",
        "fastfetch",
        "gparted",
        "syncthing",
        "keepassxc",
        "flameshot",
        "bleachbit",
    ],
    aur: &["localsend-bin", "timeshift", "ventoy-bin", "rustdesk-bin"],
    flatpak_query: "utility system",
}];

fn curated_pages_for(category: Category) -> &'static [CuratedPage] {
    match category {
        Category::All => ALL_CURATED,
        Category::Browsers => BROWSERS_CURATED,
        Category::Development => DEV_CURATED,
        Category::Gaming => GAMING_CURATED,
        Category::Media => MEDIA_CURATED,
        Category::ChatOffice => CHAT_OFFICE_CURATED,
        Category::Utilities => UTILITIES_CURATED,
    }
}

fn topics_for(category: Category) -> &'static [&'static str] {
    match category {
        Category::All => &[
            "browser", "editor", "terminal", "player", "music", "video", "notes", "chat", "game",
            "monitor", "paint", "pdf", "sync", "cloud", "wayland", "security",
        ],
        Category::Browsers => &["browser", "firefox", "chromium"],
        Category::Development => &["editor", "terminal", "ide", "git", "rust"],
        Category::Gaming => &["game", "emulator", "steam", "proton"],
        Category::Media => &["video", "music", "audio", "player", "photo"],
        Category::ChatOffice => &["chat", "mail", "notes", "office", "pdf"],
        Category::Utilities => &["monitor", "backup", "sync", "cloud", "security"],
    }
}

pub fn topic_for_page(category: Category, page: usize) -> Option<&'static str> {
    let curated = curated_pages_for(category);
    let dynamic_idx = page.checked_sub(curated.len())?;
    topics_for(category).get(dynamic_idx).copied()
}

pub fn has_more_pages(category: Category, page: usize) -> bool {
    page < curated_pages_for(category).len() + topics_for(category).len()
}

pub fn deduplicate_packages(
    incoming: Vec<PackageSummary>,
    seen: &HashSet<String>,
) -> Vec<PackageSummary> {
    let mut local_seen = HashSet::new();
    incoming
        .into_iter()
        .filter(|pkg| {
            let key = format!("{}:{}", pkg.source.label(), pkg.id);
            !seen.contains(&key) && local_seen.insert(key)
        })
        .collect()
}

pub async fn load_featured_page(
    aur: &AurClient,
    filter: SourceFilter,
    category: Category,
    page: usize,
    seen: &HashSet<String>,
) -> (Vec<PackageSummary>, Option<String>, bool) {
    let cache_key = format!("{:?}:{:?}:{}", filter, category, page);
    if let Ok(guard) = page_cache().lock() {
        if let Some((cached_items, cached_more)) = guard.get(&cache_key) {
            let unique = deduplicate_packages(cached_items.clone(), seen);
            return (unique, None, *cached_more);
        }
    }

    let installed_map = pacman::installed_versions_map().await.unwrap_or_default();
    let has_more = has_more_pages(category, page + 1);
    let curated_pages = curated_pages_for(category);
    let net_budget = Duration::from_millis(3500);

    let (official_res, aur_res, flatpak_res) = if let Some(curated) = curated_pages.get(page) {
        tokio::join!(
            async {
                if matches!(filter, SourceFilter::All | SourceFilter::Official) {
                    pacman::get_official_summaries_by_names(curated.official, &installed_map).await
                } else {
                    Ok(Vec::new())
                }
            },
            async {
                if matches!(filter, SourceFilter::All | SourceFilter::Aur) {
                    match tokio::time::timeout(
                        net_budget,
                        aur.get_aur_summaries_by_names(curated.aur, &installed_map),
                    )
                    .await
                    {
                        Ok(r) => r,
                        Err(_) => Ok(Vec::new()),
                    }
                } else {
                    Ok(Vec::new())
                }
            },
            async {
                if matches!(filter, SourceFilter::All | SourceFilter::Flatpak) {
                    let limit = if filter == SourceFilter::Flatpak { 18 } else { 6 };
                    match tokio::time::timeout(
                        net_budget,
                        flatpak::search_flatpak(curated.flatpak_query, limit),
                    )
                    .await
                    {
                        Ok(r) => r,
                        Err(_) => Ok(Vec::new()),
                    }
                } else {
                    Ok(Vec::new())
                }
            }
        )
    } else if let Some(topic) = topic_for_page(category, page) {
        tokio::join!(
            async {
                if matches!(filter, SourceFilter::All | SourceFilter::Official) {
                    pacman::search_official(topic)
                        .await
                        .map(|v| v.into_iter().take(12).collect())
                } else {
                    Ok(Vec::new())
                }
            },
            async {
                if matches!(filter, SourceFilter::All | SourceFilter::Aur) {
                    match tokio::time::timeout(net_budget, aur.search_aur(topic, &installed_map))
                        .await
                    {
                        Ok(r) => r.map(|v| v.into_iter().take(12).collect()),
                        Err(_) => Ok(Vec::new()),
                    }
                } else {
                    Ok(Vec::new())
                }
            },
            async {
                if matches!(filter, SourceFilter::All | SourceFilter::Flatpak) {
                    match tokio::time::timeout(net_budget, flatpak::search_flatpak(topic, 10)).await
                    {
                        Ok(r) => r,
                        Err(_) => Ok(Vec::new()),
                    }
                } else {
                    Ok(Vec::new())
                }
            }
        )
    } else {
        return (Vec::new(), None, false);
    };

    let mut combined = Vec::new();
    let mut warning = None;

    match aur_res {
        Ok(pkgs) => combined.extend(pkgs),
        Err(e) => warning = Some(format!("AUR unavailable: {e}")),
    }
    match official_res {
        Ok(pkgs) => combined.extend(pkgs),
        Err(e) => {
            let msg = format!("Official error: {e}");
            warning = Some(match warning {
                Some(prev) => format!("{prev}; {msg}"),
                None => msg,
            });
        }
    }
    match flatpak_res {
        Ok(pkgs) => combined.extend(pkgs),
        Err(e) => {
            let msg = format!("Flatpak unavailable: {e}");
            warning = Some(match warning {
                Some(prev) => format!("{prev}; {msg}"),
                None => msg,
            });
        }
    }

    if !combined.is_empty() && warning.is_none() {
        if let Ok(mut guard) = page_cache().lock() {
            guard.insert(cache_key, (combined.clone(), has_more));
        }
    }

    let unique = deduplicate_packages(combined, seen);
    (unique, warning, has_more)
}

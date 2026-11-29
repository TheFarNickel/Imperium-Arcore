use std::collections::HashMap;
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

use serde::Deserialize;
use tokio::process::Command;

use crate::model::{PackageDetail, PackageSource, PackageSummary, StoreError, UpdateItem};

const FLATHUB_SEARCH_URL: &str = "https://flathub.org/api/v2/search";
const FLATHUB_APPSTREAM_URL: &str = "https://flathub.org/api/v2/appstream";

fn flathub_http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .user_agent("imperium-arcore/0.1")
            .build()
            .expect("failed to initialize Flathub HTTP client")
    })
}

pub fn is_available() -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|d| d.join("flatpak").is_file()))
        .unwrap_or(false)
}

async fn run_flatpak(args: &[&str]) -> Result<String, StoreError> {
    let output = Command::new("flatpak")
        .env("LC_ALL", "C")
        .args(args)
        .output()
        .await?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    if output.status.success() {
        return Ok(stdout);
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(StoreError::Command {
        cmd: format!("flatpak {}", args.join(" ")),
        message: if stderr.is_empty() {
            format!("exited with status {}", output.status)
        } else {
            stderr
        },
    })
}

pub fn parse_flatpak_list_output(stdout: &str) -> Vec<PackageSummary> {
    stdout
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            let cols: Vec<&str> = line.split('\t').collect();
            let app_id = cols.first()?.trim();
            if app_id.is_empty() {
                return None;
            }
            let name = cols
                .get(1)
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or(app_id);
            let version = cols.get(2).map(|s| s.trim()).unwrap_or("");
            let origin = cols
                .get(3)
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or("flathub");
            let desc = cols.get(4).map(|s| s.trim()).unwrap_or("");
            Some(PackageSummary {
                id: app_id.to_string(),
                name: name.to_string(),
                version: version.to_string(),
                description: desc.to_string(),
                source: PackageSource::Flatpak(origin.to_string()),
                installed: true,
                installed_version: Some(version.to_string()),
                votes: None,
                popularity: None,
                out_of_date: None,
                icon_hint: None,
            })
        })
        .collect()
}

pub fn parse_flatpak_updates_output(
    stdout: &str,
    installed_map: &HashMap<String, String>,
) -> Vec<UpdateItem> {
    stdout
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            let cols: Vec<&str> = line.split('\t').collect();
            let app_id = cols.first()?.trim();
            if app_id.is_empty() {
                return None;
            }
            let name = cols
                .get(1)
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or(app_id);
            let new_ver = cols
                .get(2)
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or("latest");
            let origin = cols
                .get(3)
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or("flathub");
            let old_ver = installed_map
                .get(app_id)
                .cloned()
                .unwrap_or_else(|| "installed".to_string());
            Some(UpdateItem {
                id: app_id.to_string(),
                name: name.to_string(),
                old_version: old_ver,
                new_version: new_ver.to_string(),
                source: PackageSource::Flatpak(origin.to_string()),
            })
        })
        .collect()
}

#[derive(Debug, Deserialize)]
struct FlathubSearchResponse {
    #[serde(default)]
    hits: Vec<FlathubHit>,
}

#[derive(Debug, Deserialize)]
struct FlathubHit {
    app_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    installs_last_month: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct FlathubAppstream {
    #[serde(default)]
    name: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    developer_name: Option<String>,
    #[serde(default)]
    project_license: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    urls: HashMap<String, String>,
    #[serde(default)]
    releases: Vec<FlathubRelease>,
    #[serde(default)]
    screenshots: Vec<FlathubScreenshot>,
}

#[derive(Debug, Deserialize)]
struct FlathubScreenshot {
    #[serde(default)]
    sizes: Vec<FlathubScreenshotSize>,
}

#[derive(Debug, Deserialize)]
struct FlathubScreenshotSize {
    #[serde(default)]
    src: String,
    #[serde(default)]
    width: String,
}

#[derive(Debug, Deserialize)]
struct FlathubRelease {
    #[serde(default)]
    version: Option<String>,
}

pub async fn installed_flatpaks_map() -> HashMap<String, String> {
    if !is_available() {
        return HashMap::new();
    }
    let Ok(out) = run_flatpak(&["list", "--app", "--columns=application,version"]).await else {
        return HashMap::new();
    };
    out.lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let id = parts.next()?.trim();
            if id.is_empty() {
                return None;
            }
            let ver = parts.next().map(|s| s.trim()).unwrap_or("").to_string();
            Some((id.to_string(), ver))
        })
        .collect()
}

pub async fn list_installed_flatpaks() -> Result<Vec<PackageSummary>, StoreError> {
    if !is_available() {
        return Ok(Vec::new());
    }
    let out = run_flatpak(&[
        "list",
        "--app",
        "--columns=application,name,version,origin,description",
    ])
    .await?;
    Ok(parse_flatpak_list_output(&out))
}

pub async fn search_flatpak(
    query: &str,
    limit: usize,
) -> Result<Vec<PackageSummary>, StoreError> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let installed_map = installed_flatpaks_map().await;

    let payload = serde_json::json!({
        "query": q,
        "hits_per_page": limit.min(50)
    });

    if let Ok(resp) = flathub_http()
        .post(FLATHUB_SEARCH_URL)
        .json(&payload)
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(parsed) = resp.json::<FlathubSearchResponse>().await {
                let items = parsed
                    .hits
                    .into_iter()
                    .map(|hit| {
                        let iv = installed_map.get(&hit.app_id).cloned();
                        PackageSummary {
                            id: hit.app_id.clone(),
                            name: if hit.name.is_empty() {
                                hit.app_id
                            } else {
                                hit.name
                            },
                            version: iv.clone().unwrap_or_else(|| "flathub".to_string()),
                            description: hit.summary,
                            source: PackageSource::Flatpak("flathub".to_string()),
                            installed: iv.is_some(),
                            installed_version: iv,
                            votes: hit.installs_last_month,
                            popularity: None,
                            out_of_date: None,
                            icon_hint: hit.icon,
                        }
                    })
                    .collect();
                return Ok(items);
            }
        }
    }

    if !is_available() {
        return Ok(Vec::new());
    }

    let out = run_flatpak(&[
        "search",
        "--columns=application,name,description,version,remotes",
        q,
    ])
    .await?;

    let items = out
        .lines()
        .take(limit)
        .filter_map(|line| {
            let cols: Vec<&str> = line.split('\t').collect();
            let app_id = cols.first()?.trim();
            if app_id.is_empty() || app_id.eq_ignore_ascii_case("No matches found") {
                return None;
            }
            let name = cols.get(1).map(|s| s.trim()).unwrap_or(app_id);
            let desc = cols.get(2).map(|s| s.trim()).unwrap_or("");
            let ver = cols.get(3).map(|s| s.trim()).unwrap_or("");
            let remote = cols
                .get(4)
                .and_then(|s| s.split(',').next())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or("flathub");
            let iv = installed_map.get(app_id).cloned();
            Some(PackageSummary {
                id: app_id.to_string(),
                name: name.to_string(),
                version: ver.to_string(),
                description: desc.to_string(),
                source: PackageSource::Flatpak(remote.to_string()),
                installed: iv.is_some(),
                installed_version: iv,
                votes: None,
                popularity: None,
                out_of_date: None,
                icon_hint: None,
            })
        })
        .collect();

    Ok(items)
}

pub async fn get_flatpak_detail(
    app_id: &str,
    remote: &str,
    installed: bool,
) -> Result<PackageDetail, StoreError> {
    let installed_map = installed_flatpaks_map().await;
    let is_inst = installed || installed_map.contains_key(app_id);
    let inst_ver = installed_map.get(app_id).cloned();

    let mut name = app_id.to_string();
    let mut description = String::new();
    let mut version = inst_ver.clone().unwrap_or_default();
    let mut maintainer = None;
    let mut licenses = Vec::new();
    let mut url = None;
    let mut installed_size = None;
    let mut download_size = None;
    let mut permissions = Vec::new();
    let mut screenshots = Vec::new();
    let mut icon_hint = None;

    if let Ok(resp) = flathub_http()
        .get(format!("{FLATHUB_APPSTREAM_URL}/{}", urlencoding::encode(app_id)))
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(app) = resp.json::<FlathubAppstream>().await {
                if !app.name.is_empty() {
                    name = app.name;
                }
                if !app.summary.is_empty() {
                    description = app.summary;
                }
                maintainer = app.developer_name;
                if let Some(lic) = app.project_license {
                    if !lic.is_empty() {
                        licenses.push(lic);
                    }
                }
                url = app.urls.get("homepage").cloned();
                icon_hint = app.icon;
                if version.is_empty() {
                    if let Some(v) = app.releases.first().and_then(|r| r.version.clone()) {
                        version = v;
                    }
                }
                for shot in app.screenshots.into_iter().take(4) {
                    let best = shot
                        .sizes
                        .iter()
                        .max_by_key(|s| s.width.parse::<u32>().unwrap_or(0))
                        .or_else(|| shot.sizes.first());
                    if let Some(s) = best {
                        if !s.src.is_empty() {
                            screenshots.push(s.src.clone());
                        }
                    }
                }
            }
        }
    }

    if is_available() {
        let info_out = if is_inst {
            run_flatpak(&["info", app_id]).await.ok()
        } else {
            let rem = if remote.is_empty() { "flathub" } else { remote };
            run_flatpak(&["remote-info", rem, app_id]).await.ok()
        };

        if let Some(out) = info_out {
            for line in out.lines() {
                if let Some((k, v)) = line.split_once(':') {
                    let key = k.trim();
                    let val = v.trim();
                    match key {
                        "Version" if !val.is_empty() => version = val.to_string(),
                        "License" if licenses.is_empty() && !val.is_empty() => {
                            licenses.push(val.to_string())
                        }
                        "Installed" if !val.is_empty() => installed_size = Some(val.to_string()),
                        "Download" if !val.is_empty() => download_size = Some(val.to_string()),
                        _ => {}
                    }
                }
            }
        }

        if is_inst {
            if let Ok(perm_out) = run_flatpak(&["info", "--show-permissions", app_id]).await {
                for line in perm_out.lines() {
                    let t = line.trim();
                    if !t.is_empty() && !t.starts_with('[') {
                        permissions.push(t.to_string());
                    }
                }
            }
        }
    }

    let summary = PackageSummary {
        id: app_id.to_string(),
        name,
        version: if version.is_empty() {
            "latest".to_string()
        } else {
            version
        },
        description,
        source: PackageSource::Flatpak(if remote.is_empty() {
            "flathub".to_string()
        } else {
            remote.to_string()
        }),
        installed: is_inst,
        installed_version: inst_ver,
        votes: None,
        popularity: None,
        out_of_date: None,
        icon_hint,
    };

    Ok(PackageDetail {
        summary,
        package_base: None,
        url,
        maintainer,
        licenses,
        depends: Vec::new(),
        make_depends: Vec::new(),
        opt_depends: Vec::new(),
        permissions,
        installed_size,
        download_size,
        screenshots,
        appimage: None,
        can_launch: is_inst,
    })
}

pub async fn check_flatpak_updates() -> Result<Vec<UpdateItem>, StoreError> {
    if !is_available() {
        return Ok(Vec::new());
    }
    let installed_map = installed_flatpaks_map().await;
    let out = run_flatpak(&[
        "remote-ls",
        "--updates",
        "--app",
        "--columns=application,name,version,origin",
    ])
    .await?;
    Ok(parse_flatpak_updates_output(&out, &installed_map))
}

pub fn launch_flatpak(app_id: &str) -> Result<(), StoreError> {
    std::process::Command::new("flatpak")
        .args(["run", app_id])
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
    fn test_parse_flatpak_list_and_updates() {
        let list = "org.mozilla.firefox\tFirefox\t135.0\tflathub\tWeb browser\n";
        let items = parse_flatpak_list_output(list);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "org.mozilla.firefox");
        assert_eq!(items[0].name, "Firefox");
        assert_eq!(items[0].source, PackageSource::Flatpak("flathub".into()));

        let mut map = HashMap::new();
        map.insert("org.mozilla.firefox".into(), "134.0".into());
        let upd = parse_flatpak_updates_output(
            "org.mozilla.firefox\tFirefox\t135.0\tflathub\n",
            &map,
        );
        assert_eq!(upd.len(), 1);
        assert_eq!(upd[0].old_version, "134.0");
        assert_eq!(upd[0].new_version, "135.0");
    }
}

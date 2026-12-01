use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Stdio;
use tokio::process::Command;

use crate::backend::xdg;
use crate::model::{
    InstalledFilter, PackageDetail, PackageSource, PackageSummary, StoreError, UpdateItem,
};

async fn run_pacman(args: &[&str], allow_empty_exit1: bool) -> Result<String, StoreError> {
    let output = Command::new("pacman")
        .env("LC_ALL", "C")
        .args(args)
        .output()
        .await?;

    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    if output.status.success() {
        return Ok(stdout);
    }

    if allow_empty_exit1 && output.status.code() == Some(1) && stdout.trim().is_empty() {
        return Ok(String::new());
    }

    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(StoreError::Command {
        cmd: format!("pacman {}", args.join(" ")),
        message: if stderr.is_empty() {
            format!("exited with status {}", output.status)
        } else {
            stderr
        },
    })
}

fn repo_to_source(repo: &str) -> PackageSource {
    if repo.eq_ignore_ascii_case("chaotic-aur") {
        PackageSource::ChaoticAur
    } else if repo == "local" {
        PackageSource::Official("local".to_string())
    } else {
        PackageSource::Official(repo.to_string())
    }
}

pub fn parse_search_output(stdout: &str) -> Vec<PackageSummary> {
    let mut results = Vec::new();
    let mut lines = stdout.lines().peekable();

    while let Some(header) = lines.next() {
        if header.trim().is_empty() || header.starts_with(' ') || header.starts_with('\t') {
            continue;
        }

        let Some((repo_and_name, rest)) = header.split_once(' ') else {
            continue;
        };
        let Some((repo, name)) = repo_and_name.split_once('/') else {
            continue;
        };

        let rest_trimmed = rest.trim_start();
        let mut tokens = rest_trimmed.split_whitespace();
        let Some(version) = tokens.next() else {
            continue;
        };

        let remainder = rest_trimmed[version.len()..].trim();
        let (installed, installed_version) = if let Some(start) = remainder.find("[installed") {
            let bracket = &remainder[start..];
            if let Some(end) = bracket.find(']') {
                let inner = &bracket[1..end];
                if let Some(ver) = inner.strip_prefix("installed:") {
                    (true, Some(ver.trim().to_string()))
                } else {
                    (true, Some(version.to_string()))
                }
            } else {
                (true, Some(version.to_string()))
            }
        } else if repo == "local" {
            (true, Some(version.to_string()))
        } else {
            (false, None)
        };

        let mut desc_lines = Vec::new();
        while let Some(next_line) = lines.peek() {
            if next_line.starts_with(' ') || next_line.starts_with('\t') {
                desc_lines.push(next_line.trim());
                lines.next();
            } else {
                break;
            }
        }

        results.push(PackageSummary {
            id: name.to_string(),
            name: name.to_string(),
            version: version.to_string(),
            description: desc_lines.join(" "),
            source: repo_to_source(repo),
            installed,
            installed_version,
            votes: None,
            popularity: None,
            out_of_date: None,
            icon_hint: None,
        });
    }

    results
}

pub fn parse_info_output(stdout: &str, installed: bool) -> Option<PackageDetail> {
    let mut fields: HashMap<String, Vec<String>> = HashMap::new();
    let mut current_key: Option<String> = None;

    for line in stdout.lines() {
        if line.trim().is_empty() {
            if !fields.is_empty() {
                break;
            }
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some(ref key) = current_key {
                if let Some(vals) = fields.get_mut(key) {
                    vals.push(line.trim().to_string());
                }
            }
            continue;
        }

        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_string();
            let val = v.trim().to_string();
            fields.entry(key.clone()).or_default().push(val);
            current_key = Some(key);
        }
    }

    let first_val = |key: &str| -> Option<String> {
        let v = fields.get(key)?.first()?.trim();
        if v.is_empty() || v == "None" {
            None
        } else {
            Some(v.to_string())
        }
    };

    let split_list = |key: &str| -> Vec<String> {
        fields
            .get(key)
            .map(|lines| {
                lines
                    .iter()
                    .flat_map(|l| l.split_whitespace())
                    .filter(|s| !s.is_empty() && *s != "None")
                    .map(|s| s.to_string())
                    .collect()
            })
            .unwrap_or_default()
    };

    let opt_deps = fields
        .get("Optional Deps")
        .map(|lines| {
            lines
                .iter()
                .map(|l| l.trim())
                .filter(|l| !l.is_empty() && *l != "None")
                .map(|l| l.to_string())
                .collect()
        })
        .unwrap_or_default();

    let name = first_val("Name")?;
    let version = first_val("Version").unwrap_or_default();
    let description = fields
        .get("Description")
        .map(|lines| lines.join(" "))
        .unwrap_or_default();
    let repo = first_val("Repository").unwrap_or_else(|| "local".to_string());

    let summary = PackageSummary {
        id: name.clone(),
        name,
        version: version.clone(),
        description,
        source: repo_to_source(&repo),
        installed,
        installed_version: if installed { Some(version) } else { None },
        votes: None,
        popularity: None,
        out_of_date: None,
        icon_hint: None,
    };

    Some(PackageDetail {
        summary,
        package_base: first_val("Base"),
        url: first_val("URL"),
        maintainer: first_val("Packager"),
        licenses: split_list("Licenses"),
        depends: split_list("Depends On"),
        make_depends: Vec::new(),
        opt_depends: opt_deps,
        permissions: Vec::new(),
        installed_size: first_val("Installed Size"),
        download_size: first_val("Download Size"),
        screenshots: Vec::new(),
        appimage: None,
        can_launch: installed,
    })
}

pub fn parse_updates_output(stdout: &str) -> Vec<UpdateItem> {
    stdout
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.contains("[ignored]") {
                return None;
            }
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            if parts.len() >= 4 && parts[2] == "->" {
                Some(UpdateItem {
                    id: parts[0].to_string(),
                    name: parts[0].to_string(),
                    old_version: parts[1].to_string(),
                    new_version: parts[3].to_string(),
                    source: PackageSource::Official("official".to_string()),
                })
            } else {
                None
            }
        })
        .collect()
}

pub fn parse_installed_map(stdout: &str) -> HashMap<String, String> {
    stdout
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let name = parts.next()?.to_string();
            let version = parts.next()?.to_string();
            Some((name, version))
        })
        .collect()
}

pub fn escape_posix_ere(query: &str) -> String {
    let mut escaped = String::with_capacity(query.len());
    for ch in query.chars() {
        if matches!(
            ch,
            '.' | '^' | '$' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '\\' | '|'
        ) {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}

pub async fn search_official(query: &str) -> Result<Vec<PackageSummary>, StoreError> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let escaped = escape_posix_ere(q);
    let out = run_pacman(&["-Ss", "--", &escaped], true).await?;
    Ok(parse_search_output(&out))
}

pub async fn installed_versions_map() -> Result<HashMap<String, String>, StoreError> {
    let out = run_pacman(&["-Q"], true).await?;
    Ok(parse_installed_map(&out))
}

pub async fn list_foreign_versions() -> Result<Vec<(String, String)>, StoreError> {
    let out = run_pacman(&["-Qm"], true).await?;
    Ok(parse_installed_map(&out).into_iter().collect())
}

pub async fn list_installed_pacman(
    filter: InstalledFilter,
) -> Result<Vec<PackageSummary>, StoreError> {
    let (all_qs, foreign_out, explicit_out) = tokio::try_join!(
        run_pacman(&["-Qs"], true),
        run_pacman(&["-Qm"], true),
        async {
            if filter == InstalledFilter::Explicit {
                run_pacman(&["-Qe"], true).await
            } else {
                Ok(String::new())
            }
        }
    )?;

    let foreign_set: HashSet<String> = parse_installed_map(&foreign_out).into_keys().collect();
    let explicit_set: HashSet<String> = parse_installed_map(&explicit_out).into_keys().collect();

    let mut pkgs = parse_search_output(&all_qs);
    for pkg in &mut pkgs {
        pkg.installed = true;
        pkg.installed_version = Some(pkg.version.clone());
        if foreign_set.contains(&pkg.name) {
            pkg.source = PackageSource::Aur;
        }
    }

    let filtered = match filter {
        InstalledFilter::All => pkgs,
        InstalledFilter::Official => pkgs
            .into_iter()
            .filter(|p| !foreign_set.contains(&p.name))
            .collect(),
        InstalledFilter::Explicit => pkgs
            .into_iter()
            .filter(|p| explicit_set.contains(&p.name))
            .collect(),
        InstalledFilter::Aur => pkgs
            .into_iter()
            .filter(|p| foreign_set.contains(&p.name))
            .collect(),
        InstalledFilter::Flatpak | InstalledFilter::AppImage => Vec::new(),
    };

    Ok(filtered)
}

pub async fn get_official_detail(name: &str, installed: bool) -> Result<PackageDetail, StoreError> {
    let flag = if installed { "-Qi" } else { "-Si" };
    let out = run_pacman(&[flag, "--", name], false).await?;
    parse_info_output(&out, installed).ok_or_else(|| StoreError::NotFound(name.to_string()))
}

pub fn parse_multi_info_summaries(
    stdout: &str,
    installed_map: &HashMap<String, String>,
) -> Vec<PackageSummary> {
    let mut results = Vec::new();
    for block in stdout.split("\n\n") {
        if block.trim().is_empty() {
            continue;
        }
        if let Some(mut detail) = parse_info_output(block, false) {
            if let Some(iv) = installed_map.get(&detail.summary.name) {
                detail.summary.installed = true;
                detail.summary.installed_version = Some(iv.clone());
            }
            results.push(detail.summary);
        }
    }
    results
}

pub async fn get_official_summaries_by_names(
    names: &[&str],
    installed_map: &HashMap<String, String>,
) -> Result<Vec<PackageSummary>, StoreError> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let mut args = vec!["-Si", "--"];
    args.extend_from_slice(names);
    let output = Command::new("pacman")
        .env("LC_ALL", "C")
        .args(&args)
        .output()
        .await?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(parse_multi_info_summaries(&stdout, installed_map))
}

pub async fn has_chaotic_aur() -> bool {
    Command::new("pacman")
        .env("LC_ALL", "C")
        .args(["-Slq", "chaotic-aur"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .map(|s| s.success())
        .unwrap_or(false)
}

pub async fn list_chaotic_page(
    offset: usize,
    limit: usize,
) -> Result<(Vec<PackageSummary>, bool), StoreError> {
    let output = Command::new("pacman")
        .env("LC_ALL", "C")
        .args(["-Sl", "chaotic-aur"])
        .output()
        .await?;
    if !output.status.success() {
        return Ok((Vec::new(), false));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut names: Vec<String> = Vec::new();
    for line in stdout.lines() {
        let mut parts = line.split_whitespace();
        let _repo = parts.next();
        if let Some(pkg) = parts.next() {
            names.push(pkg.to_string());
        }
    }
    let total = names.len();
    if offset >= total {
        return Ok((Vec::new(), false));
    }
    let end = (offset + limit).min(total);
    let slice: Vec<&str> = names[offset..end].iter().map(|s| s.as_str()).collect();
    let installed_map = installed_versions_map().await.unwrap_or_default();
    let mut summaries = get_official_summaries_by_names(&slice, &installed_map).await?;
    for pkg in &mut summaries {
        pkg.source = PackageSource::ChaoticAur;
    }
    Ok((summaries, end < total))
}

pub async fn check_official_updates() -> Result<Vec<UpdateItem>, StoreError> {
    let out = run_pacman(&["-Qu"], true).await?;
    Ok(parse_updates_output(&out))
}

#[derive(Debug, Clone)]
pub struct DesktopOverride {
    pub file_name: String,
    pub name: String,
    pub comment: String,
    pub exec: String,
    pub icon: String,
    pub no_display: bool,
    pub is_user_override: bool,
    pub source_path: String,
}

pub async fn list_explicit_names() -> HashSet<String> {
    let Ok(out) = run_pacman(&["-Qeq"], true).await else {
        return HashSet::new();
    };
    out.lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

pub async fn list_orphan_packages() -> Vec<String> {
    let Ok(out) = run_pacman(&["-Qdtq"], true).await else {
        return Vec::new();
    };
    out.lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

pub async fn list_package_files(pkg_name: &str) -> Vec<String> {
    let Ok(out) = run_pacman(&["-Qlq", "--", pkg_name], true).await else {
        return Vec::new();
    };
    out.lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty() && !l.ends_with('/'))
        .collect()
}

fn user_applications_dir() -> std::path::PathBuf {
    xdg::user_applications_dir()
}

pub async fn load_desktop_override(
    pkg_name: &str,
    flatpak_app_id: Option<&str>,
) -> Option<DesktopOverride> {
    let system_path = if let Some(app_id) = flatpak_app_id {
        let user_fp = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_default()
            .join(format!(
                ".local/share/flatpak/exports/share/applications/{app_id}.desktop"
            ));
        let sys_fp = std::path::PathBuf::from(format!(
            "/var/lib/flatpak/exports/share/applications/{app_id}.desktop"
        ));
        if user_fp.is_file() {
            Some(user_fp.to_string_lossy().into_owned())
        } else if sys_fp.is_file() {
            Some(sys_fp.to_string_lossy().into_owned())
        } else {
            None
        }
    } else {
        find_desktop_file_for_package(pkg_name).await
    }?;

    let file_name = Path::new(&system_path)
        .file_name()
        .and_then(|n| n.to_str())?
        .to_string();

    let override_path = user_applications_dir().join(&file_name);
    let (read_path, is_user_override) = if override_path.is_file() {
        (override_path.to_string_lossy().into_owned(), true)
    } else {
        (system_path.clone(), false)
    };

    let content = std::fs::read_to_string(&read_path).ok()?;
    let mut name = String::new();
    let mut comment = String::new();
    let mut exec = String::new();
    let mut icon = String::new();
    let mut no_display = false;
    let mut in_entry = false;

    for line in content.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_entry = t == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some(v) = t.strip_prefix("Name=") {
            if name.is_empty() {
                name = v.to_string();
            }
        } else if let Some(v) = t.strip_prefix("Comment=") {
            if comment.is_empty() {
                comment = v.to_string();
            }
        } else if let Some(v) = t.strip_prefix("Exec=") {
            if exec.is_empty() {
                exec = v.to_string();
            }
        } else if let Some(v) = t.strip_prefix("Icon=") {
            if icon.is_empty() {
                icon = v.to_string();
            }
        } else if let Some(v) = t.strip_prefix("NoDisplay=") {
            no_display = v.eq_ignore_ascii_case("true");
        }
    }

    Some(DesktopOverride {
        file_name,
        name,
        comment,
        exec,
        icon,
        no_display,
        is_user_override,
        source_path: read_path,
    })
}

fn build_desktop_override_body(original: &str, entry: &DesktopOverride) -> String {
    let clean_name = xdg::sanitize_desktop_value(&entry.name);
    let clean_comment = xdg::sanitize_desktop_value(&entry.comment);
    let clean_exec = xdg::sanitize_desktop_value(&entry.exec);
    let clean_icon = xdg::sanitize_desktop_value(&entry.icon);

    let mut out_lines: Vec<String> = Vec::new();
    let mut in_entry = false;
    let mut wrote_name = false;
    let mut wrote_comment = false;
    let mut wrote_exec = false;
    let mut wrote_icon = false;
    let mut wrote_nodisplay = false;

    for line in original.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            if in_entry {
                if !wrote_name && !clean_name.is_empty() {
                    out_lines.push(format!("Name={clean_name}"));
                    wrote_name = true;
                }
                if !wrote_comment && !clean_comment.is_empty() {
                    out_lines.push(format!("Comment={clean_comment}"));
                    wrote_comment = true;
                }
                if !wrote_exec && !clean_exec.is_empty() {
                    out_lines.push(format!("Exec={clean_exec}"));
                    wrote_exec = true;
                }
                if !wrote_icon && !clean_icon.is_empty() {
                    out_lines.push(format!("Icon={clean_icon}"));
                    wrote_icon = true;
                }
                if !wrote_nodisplay {
                    out_lines.push(format!(
                        "NoDisplay={}",
                        if entry.no_display { "true" } else { "false" }
                    ));
                    wrote_nodisplay = true;
                }
            }
            in_entry = t == "[Desktop Entry]";
            out_lines.push(line.to_string());
            continue;
        }
        if in_entry {
            if t.starts_with("Name=") && !wrote_name {
                out_lines.push(format!("Name={clean_name}"));
                wrote_name = true;
                continue;
            }
            if t.starts_with("Comment=") && !wrote_comment {
                out_lines.push(format!("Comment={clean_comment}"));
                wrote_comment = true;
                continue;
            }
            if t.starts_with("Exec=") && !wrote_exec {
                out_lines.push(format!("Exec={clean_exec}"));
                wrote_exec = true;
                continue;
            }
            if t.starts_with("Icon=") && !wrote_icon {
                out_lines.push(format!("Icon={clean_icon}"));
                wrote_icon = true;
                continue;
            }
            if t.starts_with("NoDisplay=") {
                out_lines.push(format!(
                    "NoDisplay={}",
                    if entry.no_display { "true" } else { "false" }
                ));
                wrote_nodisplay = true;
                continue;
            }
        }
        out_lines.push(line.to_string());
    }

    if in_entry {
        if !wrote_name && !clean_name.is_empty() {
            out_lines.push(format!("Name={clean_name}"));
        }
        if !wrote_comment && !clean_comment.is_empty() {
            out_lines.push(format!("Comment={clean_comment}"));
        }
        if !wrote_exec && !clean_exec.is_empty() {
            out_lines.push(format!("Exec={clean_exec}"));
        }
        if !wrote_icon && !clean_icon.is_empty() {
            out_lines.push(format!("Icon={clean_icon}"));
        }
        if !wrote_nodisplay {
            out_lines.push(format!(
                "NoDisplay={}",
                if entry.no_display { "true" } else { "false" }
            ));
        }
    }

    format!("{}\n", out_lines.join("\n"))
}

pub fn save_desktop_override(entry: &DesktopOverride) -> Result<String, StoreError> {
    if !xdg::is_safe_filename(&entry.file_name) || !entry.file_name.ends_with(".desktop") {
        return Err(StoreError::Command {
            cmd: entry.file_name.clone(),
            message: "Invalid desktop file name".to_string(),
        });
    }
    let original = std::fs::read_to_string(&entry.source_path).unwrap_or_else(|_| {
        "[Desktop Entry]\nType=Application\n".to_string()
    });
    let body = build_desktop_override_body(&original, entry);
    let dir = user_applications_dir();
    let target = dir.join(&entry.file_name);
    xdg::atomic_write(&target, body.as_bytes())?;
    Ok(target.to_string_lossy().into_owned())
}

pub fn reset_desktop_override(file_name: &str) -> Result<(), StoreError> {
    if !xdg::is_safe_filename(file_name) {
        return Err(StoreError::Command {
            cmd: file_name.to_string(),
            message: "Invalid desktop file name".to_string(),
        });
    }
    let target = user_applications_dir().join(file_name);
    if target.is_file() {
        std::fs::remove_file(&target)?;
    }
    Ok(())
}

pub async fn find_desktop_file_for_package(pkg_name: &str) -> Option<String> {
    let out = run_pacman(&["-Qlq", "--", pkg_name], true).await.ok()?;
    for line in out.lines() {
        if line.contains("/applications/") && line.ends_with(".desktop") && Path::new(line).is_file()
        {
            return Some(line.to_string());
        }
    }
    None
}

pub async fn launch_package(pkg_name: &str) -> Result<(), StoreError> {
    if let Some(desktop) = find_desktop_file_for_package(pkg_name).await {
        let stem = Path::new(&desktop)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&desktop);
        if std::process::Command::new("gtk-launch")
            .arg(stem)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
        {
            return Ok(());
        }
        if std::process::Command::new("gio")
            .args(["launch", &desktop])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
        {
            return Ok(());
        }
    }
    Err(StoreError::Command {
        cmd: pkg_name.to_string(),
        message: "No launchable desktop entry found for this package".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_search_detects_chaotic_aur() {
        let sample = "\
chaotic-aur/zen-browser-bin 1.24.3b-1 [installed]
    Official package for Zen
extra/firefox 159.0-1
    Fast, Private & Safe Web Browser
";
        let pkgs = parse_search_output(sample);
        assert_eq!(pkgs.len(), 2);
        assert_eq!(pkgs[0].source, PackageSource::ChaoticAur);
        assert!(pkgs[0].installed);
        assert_eq!(pkgs[1].source, PackageSource::Official("extra".into()));
    }

    #[test]
    fn test_escape_posix_ere() {
        assert_eq!(escape_posix_ere("c++"), r"c\+\+");
        assert_eq!(escape_posix_ere("foo[1].bar"), r"foo\[1\]\.bar");
    }

    #[test]
    fn test_build_desktop_override_preserves_actions_and_sanitizes() {
        let original = "\
[Desktop Entry]
Type=Application
Name=Firefox
Exec=/usr/lib/firefox/firefox %u
Icon=firefox

[Desktop Action new-window]
Name=Open a New Window
Exec=/usr/lib/firefox/firefox --new-window %u
";
        let entry = DesktopOverride {
            file_name: "firefox.desktop".into(),
            name: "My Browser\nExec=injected".into(),
            comment: "Fast".into(),
            exec: "/usr/lib/firefox/firefox --private-window".into(),
            icon: "firefox".into(),
            no_display: true,
            is_user_override: true,
            source_path: String::new(),
        };
        let body = build_desktop_override_body(original, &entry);
        assert!(body.contains("Name=My BrowserExec=injected"));
        assert!(!body.contains("\nExec=injected"));
        assert!(body.contains("NoDisplay=true"));
        assert!(body.contains("[Desktop Action new-window]"));
        assert!(body.contains("Name=Open a New Window"));
        assert!(body.contains("Exec=/usr/lib/firefox/firefox --new-window %u"));
    }
}

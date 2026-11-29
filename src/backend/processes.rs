use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Mutex;

#[derive(Debug, Clone)]
pub struct SystemSnapshot {
    pub cpu_percent: f64,
    pub cpu_cores: usize,
    pub mem_used_mib: u64,
    pub mem_total_mib: u64,
    pub mem_percent: f64,
    pub total_processes: usize,
    pub processes: Vec<ProcessInfo>,
}

#[derive(Debug, Clone)]
pub struct ProcessInfo {
    pub pid: i32,
    pub name: String,
    pub cmdline: String,
    pub state: char,
    pub cpu_percent: f64,
    pub mem_mib: f64,
    pub is_user_app: bool,
}

#[derive(Default)]
struct CpuTracker {
    prev_total: u64,
    prev_idle: u64,
    prev_proc_ticks: HashMap<i32, u64>,
}

static TRACKER: Mutex<Option<CpuTracker>> = Mutex::new(None);

pub fn collect_snapshot() -> SystemSnapshot {
    let cpu_cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);

    let (total_jiffies, idle_jiffies) = read_system_cpu_jiffies();
    let (mem_total_kb, mem_avail_kb) = read_meminfo_kb();
    let mem_used_kb = mem_total_kb.saturating_sub(mem_avail_kb);
    let mem_total_mib = mem_total_kb / 1024;
    let mem_used_mib = mem_used_kb / 1024;
    let mem_percent = if mem_total_kb > 0 {
        (mem_used_kb as f64 / mem_total_kb as f64) * 100.0
    } else {
        0.0
    };

    let page_size_kb = unsafe { libc::sysconf(libc::_SC_PAGESIZE) as u64 } / 1024;
    let my_uid = unsafe { libc::getuid() };

    let mut raw_procs: Vec<(i32, String, String, char, u64, f64, bool)> = Vec::new();
    let mut next_ticks: HashMap<i32, u64> = HashMap::new();

    if let Ok(entries) = fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let fname = entry.file_name();
            let Some(pid_str) = fname.to_str() else {
                continue;
            };
            let Ok(pid) = pid_str.parse::<i32>() else {
                continue;
            };
            if pid <= 1 {
                continue;
            }
            let proc_dir = entry.path();
            let Some((name, state, proc_ticks, rss_pages)) = read_proc_stat(&proc_dir) else {
                continue;
            };
            next_ticks.insert(pid, proc_ticks);
            let cmdline = read_proc_cmdline(&proc_dir).unwrap_or_else(|| name.clone());
            let mem_mib = (rss_pages * page_size_kb) as f64 / 1024.0;
            let owned_by_user = proc_owned_by_uid(&proc_dir, my_uid);
            let is_user_app = owned_by_user && !cmdline.starts_with('[') && looks_like_app(&name, &cmdline);
            raw_procs.push((pid, name, cmdline, state, proc_ticks, mem_mib, is_user_app));
        }
    }

    let mut guard = TRACKER.lock().unwrap_or_else(|e| e.into_inner());
    let tracker = guard.get_or_insert_with(CpuTracker::default);

    let delta_total = total_jiffies.saturating_sub(tracker.prev_total);
    let delta_idle = idle_jiffies.saturating_sub(tracker.prev_idle);
    let cpu_percent = if delta_total > 0 && tracker.prev_total > 0 {
        ((delta_total.saturating_sub(delta_idle)) as f64 / delta_total as f64) * 100.0
    } else {
        0.0
    };

    let mut processes: Vec<ProcessInfo> = raw_procs
        .into_iter()
        .map(|(pid, name, cmdline, state, ticks, mem_mib, is_user_app)| {
            let proc_cpu = if delta_total > 0 {
                if let Some(&prev) = tracker.prev_proc_ticks.get(&pid) {
                    let dp = ticks.saturating_sub(prev);
                    (dp as f64 / delta_total as f64) * 100.0 * (cpu_cores as f64)
                } else {
                    0.0
                }
            } else {
                0.0
            };
            ProcessInfo {
                pid,
                name,
                cmdline,
                state,
                cpu_percent: proc_cpu.min(100.0 * cpu_cores as f64),
                mem_mib,
                is_user_app,
            }
        })
        .collect();

    tracker.prev_total = total_jiffies;
    tracker.prev_idle = idle_jiffies;
    tracker.prev_proc_ticks = next_ticks;
    drop(guard);

    let total_processes = processes.len();
    processes.sort_by(|a, b| {
        b.mem_mib
            .partial_cmp(&a.mem_mib)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    SystemSnapshot {
        cpu_percent,
        cpu_cores,
        mem_used_mib,
        mem_total_mib,
        mem_percent,
        total_processes,
        processes,
    }
}

pub fn terminate_process(pid: i32, force: bool) -> Result<(), String> {
    let my_pid = std::process::id() as i32;
    if pid <= 1 || pid == my_pid {
        return Err("Refusing to terminate protected process".to_string());
    }
    let sig = if force { libc::SIGKILL } else { libc::SIGTERM };
    let rc = unsafe { libc::kill(pid, sig) };
    if rc == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error().to_string())
    }
}

fn read_system_cpu_jiffies() -> (u64, u64) {
    let Ok(content) = fs::read_to_string("/proc/stat") else {
        return (0, 0);
    };
    let Some(first) = content.lines().next() else {
        return (0, 0);
    };
    let vals: Vec<u64> = first
        .split_whitespace()
        .skip(1)
        .filter_map(|v| v.parse::<u64>().ok())
        .collect();
    if vals.len() < 4 {
        return (0, 0);
    }
    let total: u64 = vals.iter().sum();
    let idle = vals[3] + vals.get(4).copied().unwrap_or(0);
    (total, idle)
}

fn read_meminfo_kb() -> (u64, u64) {
    let Ok(content) = fs::read_to_string("/proc/meminfo") else {
        return (0, 0);
    };
    let mut total = 0u64;
    let mut avail = 0u64;
    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
        }
    }
    (total, avail)
}

fn read_proc_stat(proc_dir: &Path) -> Option<(String, char, u64, u64)> {
    let content = fs::read_to_string(proc_dir.join("stat")).ok()?;
    let lparen = content.find('(')?;
    let rparen = content.rfind(')')?;
    if rparen <= lparen {
        return None;
    }
    let name = content[lparen + 1..rparen].to_string();
    let rest = content.get(rparen + 2..)?;
    let fields: Vec<&str> = rest.split_whitespace().collect();
    if fields.len() < 22 {
        return None;
    }
    let state = fields[0].chars().next().unwrap_or('?');
    let utime: u64 = fields[11].parse().ok()?;
    let stime: u64 = fields[12].parse().ok()?;
    let rss_pages: u64 = fields[21].parse().ok()?;
    Some((name, state, utime + stime, rss_pages))
}

fn read_proc_cmdline(proc_dir: &Path) -> Option<String> {
    let bytes = fs::read(proc_dir.join("cmdline")).ok()?;
    if bytes.is_empty() {
        return None;
    }
    let text = bytes
        .split(|&b| b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn proc_owned_by_uid(proc_dir: &Path, uid: u32) -> bool {
    let Ok(status) = fs::read_to_string(proc_dir.join("status")) else {
        return false;
    };
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("Uid:") {
            if let Some(real_uid) = rest.split_whitespace().next().and_then(|s| s.parse::<u32>().ok())
            {
                return real_uid == uid;
            }
        }
    }
    false
}

fn looks_like_app(name: &str, cmdline: &str) -> bool {
    let lower = name.to_lowercase();
    const DAEMONS: &[&str] = &[
        "systemd",
        "dbus",
        "pipewire",
        "wireplumber",
        "xdg-",
        "gvfs",
        "at-spi",
        "kworker",
        "ksoftirq",
        "bash",
        "fish",
        "zsh",
        "sh",
        "ssh-agent",
        "gpg-agent",
        "dconf",
        "portal",
        "ibus",
        "fcitx",
        "polkit",
        "kded",
        "kwin",
        "plasmashell",
    ];
    if DAEMONS.iter().any(|d| lower.starts_with(d)) {
        return false;
    }
    cmdline.contains("/usr/bin/")
        || cmdline.contains("/opt/")
        || cmdline.contains("AppImage")
        || cmdline.contains("appimage")
        || cmdline.contains("/app/")
        || cmdline.contains(".local/bin")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_collect_snapshot_returns_valid_metrics() {
        let snap = collect_snapshot();
        assert!(snap.cpu_cores >= 1);
        assert!(snap.mem_total_mib > 0);
        assert!(snap.total_processes > 0);
    }
}

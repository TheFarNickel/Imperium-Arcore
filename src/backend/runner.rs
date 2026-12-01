use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{mpsc, oneshot};

use crate::backend::appimage;
use crate::backend::auth;
use crate::backend::flatpak;
use crate::config::{AppConfig, HelperPreference};
use crate::model::{PackageSource, TaskEvent, TaskKind};

const PACMAN_LOCK_PATH: &str = "/var/lib/pacman/db.lck";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelperKind {
    Paru,
    Yay,
    MakepkgFallback,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub needs_pacman_lock_check: bool,
}

pub fn resolve_helper(pref: HelperPreference) -> HelperKind {
    match pref {
        HelperPreference::Auto => detect_helper(),
        HelperPreference::Paru => {
            if command_exists("paru") {
                HelperKind::Paru
            } else {
                detect_helper()
            }
        }
        HelperPreference::Yay => {
            if command_exists("yay") {
                HelperKind::Yay
            } else {
                detect_helper()
            }
        }
        HelperPreference::Makepkg => HelperKind::MakepkgFallback,
    }
}

pub fn active_helper_name(pref: HelperPreference) -> &'static str {
    match resolve_helper(pref) {
        HelperKind::Paru => "paru",
        HelperKind::Yay => "yay",
        HelperKind::MakepkgFallback => "makepkg",
    }
}

pub fn detect_helper() -> HelperKind {
    if command_exists("paru") {
        HelperKind::Paru
    } else if command_exists("yay") {
        HelperKind::Yay
    } else {
        HelperKind::MakepkgFallback
    }
}

fn command_exists(bin: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|dir| dir.join(bin).is_file()))
        .unwrap_or(false)
}

pub fn is_pacman_db_locked(lock_path: &Path) -> bool {
    lock_path.exists()
}

pub fn is_valid_arch_pkg_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !id.starts_with('-')
        && id.bytes().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || matches!(b, b'@' | b'.' | b'_' | b'+' | b'-')
        })
}

pub fn build_command_spec(task: &TaskKind, helper: HelperKind) -> Option<CommandSpec> {
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();

    match task {
        TaskKind::Remove { id, source, .. } => match source {
            PackageSource::Flatpak(_) => Some(CommandSpec {
                program: "flatpak".into(),
                args: s(&["uninstall", "-y", id]),
                needs_pacman_lock_check: false,
            }),
            PackageSource::AppImage => None,
            _ => Some(CommandSpec {
                program: "pkexec".into(),
                args: s(&["pacman", "-Rns", "--noconfirm", "--", id]),
                needs_pacman_lock_check: true,
            }),
        },
        TaskKind::Install { id, source, .. } | TaskKind::UpdatePackage { id, source, .. } => {
            match source {
                PackageSource::Flatpak(remote) => {
                    if matches!(task, TaskKind::UpdatePackage { .. }) {
                        Some(CommandSpec {
                            program: "flatpak".into(),
                            args: s(&["update", "-y", id]),
                            needs_pacman_lock_check: false,
                        })
                    } else {
                        let rem = if remote.is_empty() { "flathub" } else { remote };
                        Some(CommandSpec {
                            program: "flatpak".into(),
                            args: s(&["install", "-y", "--noninteractive", rem, id]),
                            needs_pacman_lock_check: false,
                        })
                    }
                }
                PackageSource::AppImage => None,
                PackageSource::Official(_) | PackageSource::ChaoticAur => {
                    if !is_valid_arch_pkg_id(id) {
                        return None;
                    }
                    Some(CommandSpec {
                        program: "pkexec".into(),
                        args: s(&["pacman", "-S", "--noconfirm", "--needed", "--", id]),
                        needs_pacman_lock_check: true,
                    })
                }
                PackageSource::Aur => {
                    if !is_valid_arch_pkg_id(id) {
                        return None;
                    }
                    match helper {
                        HelperKind::Paru => Some(CommandSpec {
                            program: "paru".into(),
                            args: s(&[
                                "-S",
                                "--noconfirm",
                                "--sudo",
                                "pkexec",
                                "--skipreview",
                                "--",
                                id,
                            ]),
                            needs_pacman_lock_check: true,
                        }),
                        HelperKind::Yay => Some(CommandSpec {
                            program: "yay".into(),
                            args: s(&[
                                "-S",
                                "--noconfirm",
                                "--sudo",
                                "pkexec",
                                "--answerdiff",
                                "None",
                                "--answerclean",
                                "None",
                                "--",
                                id,
                            ]),
                            needs_pacman_lock_check: true,
                        }),
                        HelperKind::MakepkgFallback => Some(CommandSpec {
                            program: "sh".into(),
                            args: vec![
                                "-c".into(),
                                "set -e; tmp=$(mktemp -d); trap 'rm -rf \"$tmp\"' EXIT; git clone --depth 1 \"https://aur.archlinux.org/$1.git\" \"$tmp/pkg\"; cd \"$tmp/pkg\"; PACMAN_AUTH=pkexec makepkg -si --noconfirm".into(),
                                "--".into(),
                                id.clone(),
                            ],
                            needs_pacman_lock_check: true,
                        }),
                    }
                }
            }
        }
        TaskKind::UpdateAll => match helper {
            HelperKind::Paru => Some(CommandSpec {
                program: "paru".into(),
                args: s(&["-Syu", "--noconfirm", "--sudo", "pkexec", "--skipreview"]),
                needs_pacman_lock_check: true,
            }),
            HelperKind::Yay => Some(CommandSpec {
                program: "yay".into(),
                args: s(&[
                    "-Syu",
                    "--noconfirm",
                    "--sudo",
                    "pkexec",
                    "--answerdiff",
                    "None",
                    "--answerclean",
                    "None",
                ]),
                needs_pacman_lock_check: true,
            }),
            HelperKind::MakepkgFallback => Some(CommandSpec {
                program: "pkexec".into(),
                args: s(&["pacman", "-Syu", "--noconfirm"]),
                needs_pacman_lock_check: true,
            }),
        },
        TaskKind::CleanOrphans { packages } => {
            if packages.is_empty() {
                return None;
            }
            let mut args = s(&["pacman", "-Rns", "--noconfirm", "--"]);
            args.extend(packages.iter().cloned());
            Some(CommandSpec {
                program: "pkexec".into(),
                args,
                needs_pacman_lock_check: true,
            })
        }
        TaskKind::ClearPackageCache => Some(CommandSpec {
            program: "pkexec".into(),
            args: s(&["pacman", "-Sc", "--noconfirm"]),
            needs_pacman_lock_check: true,
        }),
        TaskKind::SetInstallReason { id, as_explicit } => Some(CommandSpec {
            program: "pkexec".into(),
            args: vec![
                "pacman".into(),
                "-D".into(),
                if *as_explicit {
                    "--asexplicit".into()
                } else {
                    "--asdeps".into()
                },
                "--".into(),
                id.clone(),
            ],
            needs_pacman_lock_check: true,
        }),
        TaskKind::EnableChaoticAur => Some(CommandSpec {
            program: "pkexec".into(),
            args: vec![
                "sh".into(),
                "-c".into(),
                "set -e; (pacman-key --recv-key 3056513887B78AEB --keyserver keyserver.ubuntu.com || pacman-key --recv-key 3056513887B78AEB --keyserver hkps://keys.openpgp.org); pacman-key --lsign-key 3056513887B78AEB; pacman -U --noconfirm 'https://cdn-mirror.chaotic.cx/chaotic-aur/chaotic-keyring.pkg.tar.zst' 'https://cdn-mirror.chaotic.cx/chaotic-aur/chaotic-mirrorlist.pkg.tar.zst'; if ! grep -q '^\\[chaotic-aur\\]' /etc/pacman.conf; then printf '\\n[chaotic-aur]\\nInclude = /etc/pacman.d/chaotic-mirrorlist\\n' >> /etc/pacman.conf; fi; pacman -Syu --noconfirm".into(),
            ],
            needs_pacman_lock_check: true,
        }),
        TaskKind::DownloadAppImageGitHub { .. } | TaskKind::UpdateAppImage { .. } => None,
    }
}

pub fn classify_exit_status(code: Option<i32>, cancelled: bool) -> (bool, String) {
    if cancelled {
        return (false, "Cancelled by user".to_string());
    }
    match code {
        Some(0) => (true, "Completed successfully".to_string()),
        Some(126) | Some(127) => (false, "Authentication cancelled".to_string()),
        Some(c) => (false, format!("Failed with exit code {c}")),
        None => (false, "Terminated by signal".to_string()),
    }
}

#[derive(Clone)]
pub struct TaskRunnerHandle {
    tx: mpsc::UnboundedSender<TaskKind>,
    pending: Arc<AtomicUsize>,
    in_flight: Arc<Mutex<Vec<TaskKind>>>,
    cancel_slot: Arc<Mutex<Option<oneshot::Sender<()>>>>,
    helper_pref: Arc<Mutex<HelperPreference>>,
    appimage_dir: Arc<Mutex<String>>,
    remember_password: Arc<AtomicBool>,
    event_tx: async_channel::Sender<TaskEvent>,
}

impl TaskRunnerHandle {
    pub fn spawn(rt: &tokio::runtime::Handle) -> (Self, async_channel::Receiver<TaskEvent>) {
        let (tx, mut rx) = mpsc::unbounded_channel::<TaskKind>();
        let (event_tx, event_rx) = async_channel::unbounded::<TaskEvent>();
        let pending = Arc::new(AtomicUsize::new(0));
        let in_flight: Arc<Mutex<Vec<TaskKind>>> = Arc::new(Mutex::new(Vec::new()));
        let cancel_slot: Arc<Mutex<Option<oneshot::Sender<()>>>> = Arc::new(Mutex::new(None));
        let default_cfg = AppConfig::load();
        let helper_pref = Arc::new(Mutex::new(default_cfg.aur_helper));
        let appimage_dir = Arc::new(Mutex::new(default_cfg.appimage_dir));
        let remember_password = Arc::new(AtomicBool::new(default_cfg.remember_password));

        let worker_pending = Arc::clone(&pending);
        let worker_in_flight = Arc::clone(&in_flight);
        let worker_cancel = Arc::clone(&cancel_slot);
        let worker_helper = Arc::clone(&helper_pref);
        let worker_dir = Arc::clone(&appimage_dir);
        let worker_auth = Arc::clone(&remember_password);
        let worker_events = event_tx.clone();

        rt.spawn(async move {
            while let Some(task) = rx.recv().await {
                let remaining = worker_pending.fetch_sub(1, Ordering::SeqCst).saturating_sub(1);
                let _ = worker_events
                    .send(TaskEvent::QueueUpdated { pending: remaining })
                    .await;

                let pref = worker_helper
                    .lock()
                    .map(|g| *g)
                    .unwrap_or(HelperPreference::Auto);
                let helper = resolve_helper(pref);
                let dest = worker_dir
                    .lock()
                    .map(|g| PathBuf::from(g.clone()))
                    .unwrap_or_else(|_| PathBuf::from(AppConfig::default().appimage_dir));
                let use_saved_auth = worker_auth.load(Ordering::SeqCst);

                run_single_task(
                    &task,
                    helper,
                    &dest,
                    use_saved_auth,
                    &worker_events,
                    &worker_cancel,
                )
                .await;

                if let Ok(mut guard) = worker_in_flight.lock() {
                    if let Some(pos) = guard.iter().position(|t| t == &task) {
                        guard.remove(pos);
                    }
                }
            }
        });

        let handle = Self {
            tx,
            pending,
            in_flight,
            cancel_slot,
            helper_pref,
            appimage_dir,
            remember_password,
            event_tx,
        };
        (handle, event_rx)
    }

    pub fn set_helper_preference(&self, pref: HelperPreference) {
        if let Ok(mut guard) = self.helper_pref.lock() {
            *guard = pref;
        }
    }

    pub fn set_appimage_dir(&self, dir: String) {
        if let Ok(mut guard) = self.appimage_dir.lock() {
            *guard = dir;
        }
    }

    pub fn set_remember_password(&self, enabled: bool) {
        self.remember_password.store(enabled, Ordering::SeqCst);
    }

    pub fn enqueue(&self, task: TaskKind) -> bool {
        if let Ok(mut guard) = self.in_flight.lock() {
            if guard.contains(&task) {
                return false;
            }
            guard.push(task.clone());
        }
        let count = self.pending.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = self
            .event_tx
            .try_send(TaskEvent::QueueUpdated { pending: count });
        let _ = self.tx.send(task);
        true
    }

    pub fn cancel_current(&self) {
        if let Ok(mut guard) = self.cancel_slot.lock() {
            if let Some(cancel_tx) = guard.take() {
                let _ = cancel_tx.send(());
            }
        }
    }
}

async fn run_single_task(
    task: &TaskKind,
    helper: HelperKind,
    appimage_dir: &Path,
    use_saved_auth: bool,
    events: &async_channel::Sender<TaskEvent>,
    cancel_slot: &Arc<Mutex<Option<oneshot::Sender<()>>>>,
) {
    let label = task.label();
    let _ = events
        .send(TaskEvent::Started {
            label: label.clone(),
        })
        .await;

    match task {
        TaskKind::Remove {
            id,
            source: PackageSource::AppImage,
            ..
        } => {
            let (success, message) = match appimage::remove_appimage(id) {
                Ok(()) => (true, "Removed AppImage cleanly".to_string()),
                Err(e) => (false, e.to_string()),
            };
            let _ = events
                .send(TaskEvent::Finished {
                    label,
                    success,
                    message,
                })
                .await;
            return;
        }
        TaskKind::DownloadAppImageGitHub { repo } => {
            let ev_tx = events.clone();
            let res = appimage::download_and_integrate_github_appimage(
                repo,
                appimage_dir,
                None,
                move |line| {
                    let _ = ev_tx.try_send(TaskEvent::LogLine(line));
                },
            )
            .await;
            let (success, message) = match res {
                Ok(entry) => (true, format!("Installed {} ({})", entry.name, entry.version)),
                Err(e) => (false, e.to_string()),
            };
            let _ = events
                .send(TaskEvent::Finished {
                    label,
                    success,
                    message,
                })
                .await;
            return;
        }
        TaskKind::UpdateAppImage { id, .. } => {
            let existing = appimage::load_registry().into_iter().find(|e| e.id == *id);
            let Some(entry) = existing else {
                let _ = events
                    .send(TaskEvent::Finished {
                        label,
                        success: false,
                        message: "AppImage entry not found".into(),
                    })
                    .await;
                return;
            };
            let Some(ref repo) = entry.github_repo else {
                let _ = events
                    .send(TaskEvent::Finished {
                        label,
                        success: false,
                        message: "No GitHub repository configured for this AppImage".into(),
                    })
                    .await;
                return;
            };
            let ev_tx = events.clone();
            let res = appimage::download_and_integrate_github_appimage(
                repo,
                appimage_dir,
                Some(&entry),
                move |line| {
                    let _ = ev_tx.try_send(TaskEvent::LogLine(line));
                },
            )
            .await;
            let (success, message) = match res {
                Ok(updated) => (
                    true,
                    format!("Updated {} to {}", updated.name, updated.version),
                ),
                Err(e) => (false, e.to_string()),
            };
            let _ = events
                .send(TaskEvent::Finished {
                    label,
                    success,
                    message,
                })
                .await;
            return;
        }
        _ => {}
    }

    let Some(spec) = build_command_spec(task, helper) else {
        let _ = events
            .send(TaskEvent::Finished {
                label,
                success: false,
                message: "Unsupported operation".into(),
            })
            .await;
        return;
    };

    let (mut ok, mut msg) = run_command_spec(&spec, use_saved_auth, events, cancel_slot).await;

    if ok && matches!(task, TaskKind::UpdateAll) {
        if flatpak::is_available() {
            let fp_spec = CommandSpec {
                program: "flatpak".into(),
                args: vec!["update".into(), "-y".into()],
                needs_pacman_lock_check: false,
            };
            let _ = events
                .send(TaskEvent::LogLine("==> Updating Flatpak apps...".into()))
                .await;
            let (fp_ok, fp_msg) = run_command_spec(&fp_spec, false, events, cancel_slot).await;
            if !fp_ok {
                ok = false;
                msg = format!("System updated, Flatpak failed: {fp_msg}");
            }
        }

        if ok {
            if let Ok(ai_updates) = appimage::check_appimage_updates().await {
                for u in ai_updates {
                    if let Some(entry) = appimage::load_registry().into_iter().find(|e| e.id == u.id)
                    {
                        if let Some(ref repo) = entry.github_repo {
                            let ev_tx = events.clone();
                            let _ = events
                                .send(TaskEvent::LogLine(format!(
                                    "==> Updating AppImage {} ({} -> {})...",
                                    entry.name, u.old_version, u.new_version
                                )))
                                .await;
                            let _ = appimage::download_and_integrate_github_appimage(
                                repo,
                                appimage_dir,
                                Some(&entry),
                                move |line| {
                                    let _ = ev_tx.try_send(TaskEvent::LogLine(line));
                                },
                            )
                            .await;
                        }
                    }
                }
            }
        }
    }

    let _ = events
        .send(TaskEvent::Finished {
            label,
            success: ok,
            message: msg,
        })
        .await;
}

fn rewrite_for_sudo_askpass(spec: &CommandSpec) -> CommandSpec {
    if spec.program == "pkexec" {
        let mut args = Vec::with_capacity(spec.args.len() + 1);
        args.push("-A".to_string());
        args.extend(spec.args.iter().cloned());
        return CommandSpec {
            program: "sudo".to_string(),
            args,
            needs_pacman_lock_check: spec.needs_pacman_lock_check,
        };
    }

    if spec.program == "paru" || spec.program == "yay" {
        let mut args = Vec::with_capacity(spec.args.len() + 2);
        let mut i = 0;
        while i < spec.args.len() {
            if spec.args[i] == "--sudo" && spec.args.get(i + 1).map(|s| s.as_str()) == Some("pkexec")
            {
                args.push("--sudo".to_string());
                args.push("sudo".to_string());
                args.push("--sudoflags".to_string());
                args.push("-A".to_string());
                i += 2;
                continue;
            }
            args.push(spec.args[i].clone());
            i += 1;
        }
        return CommandSpec {
            program: spec.program.clone(),
            args,
            needs_pacman_lock_check: spec.needs_pacman_lock_check,
        };
    }

    if spec.program == "sh" {
        let args = spec
            .args
            .iter()
            .map(|a| a.replace("PACMAN_AUTH=pkexec", "PACMAN_AUTH='sudo -A'"))
            .collect();
        return CommandSpec {
            program: spec.program.clone(),
            args,
            needs_pacman_lock_check: spec.needs_pacman_lock_check,
        };
    }

    spec.clone()
}

async fn run_command_spec(
    spec: &CommandSpec,
    use_saved_auth: bool,
    events: &async_channel::Sender<TaskEvent>,
    cancel_slot: &Arc<Mutex<Option<oneshot::Sender<()>>>>,
) -> (bool, String) {
    if spec.needs_pacman_lock_check && is_pacman_db_locked(Path::new(PACMAN_LOCK_PATH)) {
        let _ = events
            .send(TaskEvent::LogLine(format!(
                "Error: {PACMAN_LOCK_PATH} exists. Another package manager may be running."
            )))
            .await;
        return (false, "Pacman database is locked".to_string());
    }

    let askpass_guard = if use_saved_auth {
        auth::load_password().and_then(|pwd| auth::EphemeralAskpass::create(&pwd))
    } else {
        None
    };

    let effective = if askpass_guard.is_some() {
        rewrite_for_sudo_askpass(spec)
    } else {
        spec.clone()
    };

    let _ = events
        .send(TaskEvent::LogLine(format!(
            "$ {} {}",
            effective.program,
            effective.args.join(" ")
        )))
        .await;

    let mut cmd = Command::new(&effective.program);
    cmd.args(&effective.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(ref helper) = askpass_guard {
        cmd.env("SUDO_ASKPASS", &helper.path);
    }
    unsafe {
        cmd.pre_exec(|| {
            libc::setpgid(0, 0);
            Ok(())
        });
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            let _ = events
                .send(TaskEvent::LogLine(format!("Failed to spawn process: {err}")))
                .await;
            return (false, format!("Could not start {}", spec.program));
        }
    };

    let (cancel_tx, mut cancel_rx) = oneshot::channel::<()>();
    if let Ok(mut guard) = cancel_slot.lock() {
        *guard = Some(cancel_tx);
    }

    let stdout_task = child.stdout.take().map(|out| {
        let tx = events.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(out).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = tx.send(TaskEvent::LogLine(line)).await;
            }
        })
    });

    let stderr_task = child.stderr.take().map(|err| {
        let tx = events.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(err).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = tx.send(TaskEvent::LogLine(line)).await;
            }
        })
    });

    let mut cancelled = false;
    let status = tokio::select! {
        res = child.wait() => res.ok(),
        _ = &mut cancel_rx => {
            cancelled = true;
            let _ = events.send(TaskEvent::LogLine("==> Cancelling operation (SIGTERM)...".to_string())).await;
            terminate_process_group(&mut child).await
        }
    };

    if let Ok(mut guard) = cancel_slot.lock() {
        *guard = None;
    }

    for mut task in [stdout_task, stderr_task].into_iter().flatten() {
        if tokio::time::timeout(Duration::from_millis(500), &mut task)
            .await
            .is_err()
        {
            task.abort();
        }
    }

    let code = status.and_then(|s| s.code());
    classify_exit_status(code, cancelled)
}

async fn terminate_process_group(
    child: &mut tokio::process::Child,
) -> Option<std::process::ExitStatus> {
    if let Some(pid) = child.id() {
        let pgid = -(pid as libc::pid_t);
        unsafe {
            libc::kill(pgid, libc::SIGTERM);
        }
        if let Ok(res) = tokio::time::timeout(Duration::from_secs(3), child.wait()).await {
            return res.ok();
        }
        unsafe {
            libc::kill(pgid, libc::SIGKILL);
        }
    } else {
        let _ = child.start_kill();
    }
    child.wait().await.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_flatpak_and_chaotic_command_specs() {
        let fp = TaskKind::Install {
            id: "org.mozilla.firefox".into(),
            name: "Firefox".into(),
            source: PackageSource::Flatpak("flathub".into()),
        };
        let spec = build_command_spec(&fp, HelperKind::Paru).unwrap();
        assert_eq!(spec.program, "flatpak");
        assert!(!spec.needs_pacman_lock_check);

        let chaotic = TaskKind::Install {
            id: "zen-browser-bin".into(),
            name: "zen-browser-bin".into(),
            source: PackageSource::ChaoticAur,
        };
        let spec2 = build_command_spec(&chaotic, HelperKind::Paru).unwrap();
        assert_eq!(spec2.program, "pkexec");
        assert!(spec2.needs_pacman_lock_check);
    }

    #[test]
    fn test_is_valid_arch_pkg_id() {
        assert!(is_valid_arch_pkg_id("zen-browser-bin"));
        assert!(is_valid_arch_pkg_id("lib32-gtk4+extra_1.0@test"));
        assert!(!is_valid_arch_pkg_id("../evil"));
        assert!(!is_valid_arch_pkg_id("-bad"));
        assert!(!is_valid_arch_pkg_id("pkg;rm -rf /"));
        assert!(!is_valid_arch_pkg_id(""));
    }

    #[test]
    fn test_rewrite_for_sudo_askpass_all_branches() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let pk = CommandSpec {
            program: "pkexec".into(),
            args: s(&["pacman", "-Syu", "--noconfirm"]),
            needs_pacman_lock_check: true,
        };
        let r_pk = rewrite_for_sudo_askpass(&pk);
        assert_eq!(r_pk.program, "sudo");
        assert_eq!(r_pk.args, s(&["-A", "pacman", "-Syu", "--noconfirm"]));

        let paru = CommandSpec {
            program: "paru".into(),
            args: s(&["-S", "--sudo", "pkexec", "--", "yay"]),
            needs_pacman_lock_check: true,
        };
        let r_paru = rewrite_for_sudo_askpass(&paru);
        assert_eq!(r_paru.program, "paru");
        assert_eq!(
            r_paru.args,
            s(&["-S", "--sudo", "sudo", "--sudoflags", "-A", "--", "yay"])
        );

        let sh = CommandSpec {
            program: "sh".into(),
            args: s(&["-c", "PACMAN_AUTH=pkexec makepkg -si --noconfirm"]),
            needs_pacman_lock_check: true,
        };
        let r_sh = rewrite_for_sudo_askpass(&sh);
        assert!(r_sh.args[1].contains("PACMAN_AUTH='sudo -A'"));

        let fp = CommandSpec {
            program: "flatpak".into(),
            args: s(&["update", "-y"]),
            needs_pacman_lock_check: false,
        };
        let r_fp = rewrite_for_sudo_askpass(&fp);
        assert_eq!(r_fp.program, "flatpak");
        assert_eq!(r_fp.args, s(&["update", "-y"]));
    }
}

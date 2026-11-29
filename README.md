<div align="center">
  <img src="assets/imperium-arcore.png" width="112" height="112" alt="Imperium Arcore" />
  <h1>Imperium Arcore</h1>
  <p>
    An all-in-one Rust <strong>Storefront GUI (GTK4 + Libadwaita)</strong>, <strong>TUI (Ratatui)</strong>, <strong>GitHub AppImage Store</strong>, and <strong>Live System &amp; Process Manager</strong> for Arch Linux.
  </p>
  <p>
    <img src="https://img.shields.io/badge/Arch_Linux-1793D1?style=flat-square&logo=archlinux&logoColor=white" alt="Arch Linux" />
    <img src="https://img.shields.io/badge/Rust-000000?style=flat-square&logo=rust&logoColor=white" alt="Rust" />
    <img src="https://img.shields.io/badge/AUR_%2B_Chaotic--AUR-9141AC?style=flat-square" alt="AUR + Chaotic-AUR" />
    <img src="https://img.shields.io/badge/Flatpak-1C9C8B?style=flat-square" alt="Flatpak" />
    <img src="https://img.shields.io/badge/AppImage-E66100?style=flat-square" alt="AppImage" />
    <img src="https://img.shields.io/badge/License-MIT-blue?style=flat-square" alt="MIT License" />
  </p>
</div>

---

## Quick Install

Automatically downloads prebuilt `x86_64` binaries from the latest GitHub Release (falling back to building from source if unavailable):

Install both **GUI + TUI**:
```bash
curl -fsSL https://raw.githubusercontent.com/TheFarNickel/Imperium-Arcore/main/install.sh | bash
```

Install **GUI only**:
```bash
curl -fsSL https://raw.githubusercontent.com/TheFarNickel/Imperium-Arcore/main/install.sh | bash -s -- gui
```

Install **TUI only** (zero GTK4/Libadwaita dependency):
```bash
curl -fsSL https://raw.githubusercontent.com/TheFarNickel/Imperium-Arcore/main/install.sh | bash -s -- tui
```

---

## Key Capabilities

- **Unified 5-Source Storefront:**
  - **Official Arch Repos + Chaotic-AUR:** `pacman` (`LC_ALL=C`) with automatic `chaotic-aur` detection and paginated browsing.
  - **AUR:** AUR RPC v5 search/info, `vercmp` update checks, inline `PKGBUILD` viewer with one-click copy, and `paru` / `yay` / `makepkg` execution.
  - **Flatpak (Flathub):** Flathub API v2 search, real app screenshots gallery, sandbox permissions viewer, install/remove/update, and direct launch.
  - **Built-in GitHub AppImage Store & Manager:** 36+ curated open-source apps (including a dedicated **Hidden Gems** collection), direct `owner/repo` GitHub Releases downloader, drag-and-drop `.AppImage` integration, automatic `--appimage-extract` icon extraction, `fuse2` detection, custom launch args & env vars editor, and GitHub auto-updates.
- **Full App & Package Manager (`Installed`):**
  - Clean orphaned dependencies (`pacman -Qdtq` / `pacman -Rns`) and clear pacman cache (`pacman -Sc`) in one click.
  - Edit `.desktop` launchers safely via `~/.local/share/applications/` overrides (Name, Comment, Exec flags, Icon, Hide from Menu, Reset Default).
  - Toggle package install reason (`Mark Explicit` / `Mark as Dependency`) and inspect installed file lists (`pacman -Ql`).
  - Multi-step uninstall confirmation guard to prevent accidental removals.
- **Live System & Process Manager (`Processes`):**
  - Pure-Rust `/proc` telemetry for live CPU load, RAM usage, active process count, and grouped desktop apps with real icons.
  - Graceful `Stop` (`SIGTERM`) and confirmed `Force Kill` (`SIGKILL`) directly from the store.
- **Unified Updates (`Updates`):**
  - Checks Official, Chaotic-AUR, AUR, Flatpak, and GitHub AppImages together with a true **Update All** queue.
- **Appearance & Settings:**
  - Live **Dark / Light / System** theme switching, default explore source, AUR helper selection, native AppImage folder picker, backend health readout, and icon cache management.

---

## Two Frontends, One Rust Core

| Variant | Binary | Toolkit | Runtime Dependencies |
| --- | --- | --- | --- |
| **GUI** | `imperium-arcore` | GTK4 + Libadwaita | `gtk4`, `libadwaita`, `pacman`, `polkit` |
| **TUI** | `imperium-arcore-tui` | Ratatui + Crossterm + `ratatui-image` | `pacman`, `polkit` |

---

## Arch Split Packages (`makepkg`)

Prebuilt `.pkg.tar.zst` packages are attached to every GitHub Release, or build locally:

```bash
git clone https://github.com/TheFarNickel/Imperium-Arcore.git
cd Imperium-Arcore/packaging
makepkg -s

sudo pacman -U imperium-arcore-*.pkg.tar.zst
sudo pacman -U imperium-arcore-tui-*.pkg.tar.zst
```

---

## Keyboard Shortcuts

### GUI
- `Ctrl+K`: Focus global Omni-Search
- `Ctrl+L`: Toggle live console drawer
- `Esc`: Return from package detail view

### TUI (`imperium-arcore-tui`)
| Key | Action |
| --- | --- |
| `1` / `2` / `3` / `4` | Switch tabs (`Explore` / `Installed` / `AppImages` / `Updates`) |
| `b` | Toggle Overlay Sidebar |
| `/` | Focus search or filter (`Enter` apply, `Esc` exit input) |
| `j` / `k` or `Up` / `Down` | Move selection (`PgUp` / `PgDn` jump 10 items) |
| `s` | Cycle source filter |
| `Tab` / `Shift+Tab` | Cycle categories |
| `x` | Launch selected installed app |
| `i` | Install or remove selected package |
| `a` | Add AppImage (local path or GitHub `owner/repo`) |
| `u` / `U` | Update selected / Update all |
| `p` | Toggle AUR `PKGBUILD` preview (`J` / `K` to scroll) |
| `o` | Open Settings modal |
| `l` / `c` | Toggle task log drawer / Cancel active operation |
| `q` | Quit |

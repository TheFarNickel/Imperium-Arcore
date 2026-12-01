<div align="center">
  <img src="assets/imperium-arcore.png" width="112" height="112" alt="Imperium Arcore" />
  <h1>Imperium Arcore</h1>
  <p>
    An all-in-one Rust <strong>Storefront GUI (GTK4 + Libadwaita)</strong>, <strong>Cyber-Obsidian TUI (Ratatui)</strong>, <strong>GitHub AppImage Store</strong>, and <strong>Live System &amp; Process Manager</strong> for Arch Linux.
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

## Quick Install — Prebuilt Binaries (No Compilation, Zero CPU Burn)

No Rust toolchain needed. Every command below downloads the official prebuilt `x86_64` binaries directly from [GitHub Releases](https://github.com/TheFarNickel/Imperium-Arcore/releases/latest), verifies `SHA256SUMS.txt`, installs desktop icons & `.desktop` launchers, and updates icon caches automatically.

### Recommended One-Liner (`install.sh`)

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

### Pure Binary Download Script (Never Builds From Source)

If you want a standalone one-liner that **strictly** downloads prebuilt binaries without ever cloning or invoking `cargo`:

```bash
bash -c '
set -euo pipefail
BASE="https://github.com/TheFarNickel/Imperium-Arcore/releases/latest/download"
TMP=$(mktemp -d); trap "rm -rf $TMP" EXIT
mkdir -p ~/.local/bin ~/.local/share/applications ~/.local/share/icons/hicolor/256x256/apps
curl -fsSL "$BASE/imperium-arcore-linux-x86_64.tar.gz" -o "$TMP/imperium-arcore-linux-x86_64.tar.gz"
curl -fsSL "$BASE/imperium-arcore-tui-linux-x86_64.tar.gz" -o "$TMP/imperium-arcore-tui-linux-x86_64.tar.gz"
curl -fsSL "$BASE/SHA256SUMS.txt" -o "$TMP/SHA256SUMS.txt"
(cd "$TMP" && sha256sum -c --ignore-missing SHA256SUMS.txt)
tar -xzf "$TMP/imperium-arcore-linux-x86_64.tar.gz" -C "$TMP"
tar -xzf "$TMP/imperium-arcore-tui-linux-x86_64.tar.gz" -C "$TMP"
install -Dm755 "$TMP/imperium-arcore" ~/.local/bin/imperium-arcore
install -Dm755 "$TMP/imperium-arcore-tui" ~/.local/bin/imperium-arcore-tui
install -Dm644 "$TMP/imperium-arcore.png" ~/.local/share/icons/hicolor/256x256/apps/imperium-arcore.png
awk -v bin="$HOME/.local/bin/imperium-arcore" -v icn="$HOME/.local/share/icons/hicolor/256x256/apps/imperium-arcore.png" \
  "{ if (\$0==\"Exec=imperium-arcore\") print \"Exec=\" bin; else if (\$0==\"Icon=imperium-arcore\") print \"Icon=\" icn; else print \$0 }" \
  "$TMP/io.github.imperium_arcore.App.desktop" > ~/.local/share/applications/io.github.imperium_arcore.App.desktop
gtk-update-icon-cache -f -t ~/.local/share/icons/hicolor 2>/dev/null || true
update-desktop-database ~/.local/share/applications 2>/dev/null || true
echo "Imperium Arcore installed cleanly to ~/.local/bin!"
'
```

> **In-App Auto-Updater:** Once installed (`v0.1.5+`), both the GUI and TUI automatically check for new GitHub Releases, notify you in-app, ask for your confirmation, verify `SHA256SUMS.txt`, and update the binary in place.

---

## Related Projects & Partner Stores

Check out these awesome Arch & Linux app store projects from our community:

| Project | Focus | Repository |
| --- | --- | --- |
| **AUR-store** | Fast, lightweight dedicated AUR storefront by **TheFarNickel** | [github.com/TheFarNickel/AUR-store](https://github.com/TheFarNickel/AUR-store) |
| **FlatStore** | Clean, focused Flatpak & Flathub desktop app store by **whilnew** | [github.com/whilnew/FlatStore](https://github.com/whilnew/FlatStore) |

---

## Key Capabilities

- **Unified 5-Source Storefront:**
  - **Official Arch Repos + Chaotic-AUR:** `pacman` (`LC_ALL=C`) with automatic `chaotic-aur` detection, 1-click Chaotic-AUR setup, and paginated browsing.
  - **AUR:** AUR RPC v5 search/info, `vercmp` update checks, inline `PKGBUILD` viewer with one-click copy, and `paru` / `yay` / `makepkg` execution.
  - **Flatpak (Flathub):** Flathub API v2 search, real app screenshots gallery, sandbox permissions viewer, install/remove/update, and direct launch.
  - **Built-in GitHub AppImage Store & Manager:** 36+ curated open-source apps (including a **Hidden Gems** collection), direct `owner/repo` GitHub Releases downloader, drag-and-drop `.AppImage` integration, safe passive SquashFS icon extraction (`unsquashfs`), `fuse2` detection, custom launch args & env vars editor, and cached GitHub update checks.
- **Full App & Package Manager (`Installed`):**
  - Clean orphaned dependencies (`pacman -Qdtq` / `pacman -Rns`) and clear pacman cache (`pacman -Sc`) in one click.
  - Edit `.desktop` launchers safely via `~/.local/share/applications/` overrides (Name, Comment, Exec flags, Icon, Hide from Menu, Reset Default).
  - Toggle package install reason (`Mark Explicit` / `Mark as Dependency`) and inspect installed file lists (`pacman -Ql`).
  - Escalating 3-step uninstall confirmation guard to prevent accidental removals.
- **Live System & Process Manager (`Processes`):**
  - Pure-Rust `/proc` telemetry for live CPU load, RAM usage, active process count, and grouped desktop apps with real icons (available in both GUI and TUI).
  - Graceful `Stop` (`SIGTERM`) and confirmed `Force Kill` (`SIGKILL`) directly from the store.
- **In-App Auto-Updater & Self-Healing Icon:**
  - Automatically checks GitHub Releases, prompts before downloading, verifies `SHA256SUMS.txt`, atomically swaps the binary, and offers 1-click restart.
  - Embeds the store icon directly in the binary and ensures `~/.local/share/icons` + `.desktop` paths stay valid on any machine.
- **Appearance & Settings:**
  - Live **Dark / Light / System** theme switching, default explore source, AUR helper selection, native AppImage folder picker, optional saved sudo auth vault (`chmod 600` + ephemeral `SUDO_ASKPASS`), and backend health readout.

---

## Two Frontends, One Rust Core

| Variant | Binary | Toolkit | Runtime Dependencies |
| --- | --- | --- | --- |
| **GUI** | `imperium-arcore` | GTK4 + Libadwaita | `gtk4`, `libadwaita`, `pacman`, `polkit` |
| **TUI** | `imperium-arcore-tui` | Ratatui + Crossterm + `ratatui-image` | `pacman`, `polkit` |

---

## Arch Split Packages (`makepkg`)

Prebuilt `.pkg.tar.zst` packages are attached to every GitHub Release, or build locally from `packaging/PKGBUILD`:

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
| `1` – `5` | Switch tabs (`Explore` / `Installed` / `AppImages` / `Processes` / `Updates`) |
| `b` | Toggle Command Rail sidebar |
| `/` | Focus search or filter (`Enter` apply, `Esc` clear) |
| `j` / `k` or `↑` / `↓` | Move selection (`PgUp` / `PgDn` jump 10 items, `J` / `H` scroll details) |
| `f` / `Tab` | Cycle source filter (or Process scope) / Cycle discovery categories |
| `i` / `d` / `l` | Install / Remove (3-step confirm) / Launch selected app |
| `e` | Enable Chaotic-AUR (1-click setup when on Chaotic-AUR filter) |
| `a` / `u` / `U` | Add AppImage / Update selected / Update all |
| `m` / `c` / `C` | Toggle Explicit-Dep / Clean Orphans / Clear Cache (`Installed` tab) |
| `k` / `K` | Stop (`SIGTERM`) / Force Kill (`SIGKILL`) selected process (`Processes` tab) |
| `p` | Toggle AUR `PKGBUILD` inspector |
| `V` | Download & install available Imperium Arcore app update |
| `o` / `g` / `x` | Settings / Toggle Task Console / Cancel active task |
| `?` / `q` | Keybindings Help / Quit |

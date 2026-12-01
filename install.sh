#!/usr/bin/env bash
set -euo pipefail

printf '\033[1;36m%s\033[0m\n' \
'     ◢▲◣      ██╗███╗   ███╗   ██████╗ ██████╗ ██████╗ ███████╗ ' \
'    ◢◤█◥◣     ██║████╗ ████║  ██╔════╝██╔═══██╗██╔══██╗██╔════╝ ' \
'   ◢◤ █ ◥◣    ██║██╔████╔██║  ██║     ██║   ██║██████╔╝█████╗   ' \
'  ◢◤  ◈  ◥◣   ██║██║╚██╔╝██║  ██║     ██║   ██║██╔══██╗██╔══╝   ' \
' ◢◤━━━┻━━━◥◣  ██║██║ ╚═╝ ██║██╗╚██████╗╚██████╔╝██║  ██║███████╗' \
'◢◤         ◥◣ ╚═╝╚═╝     ╚═╝╚═╝ ╚═════╝ ╚═════╝ ╚═╝  ╚═╝╚══════╝'
printf '\033[1;35m%s\033[0m\n\n' '                 I M P E R I U M   A R C O R E'

MODE="${1:-all}"
REPO_SLUG="TheFarNickel/Imperium-Arcore"
REPO_URL="https://github.com/${REPO_SLUG}.git"
RELEASE_BASE="https://github.com/${REPO_SLUG}/releases/latest/download"
ARCH="$(uname -m)"
TMP_DIR=""

cleanup() {
    if [ -n "$TMP_DIR" ] && [ -d "$TMP_DIR" ]; then
        rm -rf "$TMP_DIR"
    fi
}
trap cleanup EXIT

mkdir -p "$HOME/.local/bin" "$HOME/.local/share/applications" "$HOME/.local/share/icons/hicolor/256x256/apps"

download_prebuilt() {
    local target="$1"
    if [ "$ARCH" != "x86_64" ]; then
        return 1
    fi
    local tarball=""
    case "$target" in
        gui) tarball="imperium-arcore-linux-x86_64.tar.gz" ;;
        tui) tarball="imperium-arcore-tui-linux-x86_64.tar.gz" ;;
        *) return 1 ;;
    esac
    local stage
    stage="$(mktemp -d)"
    if curl -fsSL "${RELEASE_BASE}/${tarball}" -o "${stage}/${tarball}" 2>/dev/null; then
        if curl -fsSL "${RELEASE_BASE}/SHA256SUMS.txt" -o "${stage}/SHA256SUMS.txt" 2>/dev/null; then
            if ! (cd "${stage}" && sha256sum -c --ignore-missing --status SHA256SUMS.txt); then
                echo "Checksum verification failed for ${tarball}; falling back to source build." >&2
                rm -rf "${stage}"
                return 1
            fi
        fi
        tar -xzf "${stage}/${tarball}" -C "${stage}"
        if [ "$target" = "gui" ] && [ -f "${stage}/imperium-arcore" ]; then
            install -Dm755 "${stage}/imperium-arcore" "$HOME/.local/bin/imperium-arcore"
            if [ -f "${stage}/imperium-arcore.png" ]; then
                install -Dm644 "${stage}/imperium-arcore.png" "$HOME/.local/share/icons/hicolor/256x256/apps/imperium-arcore.png"
            fi
            if [ -f "${stage}/io.github.imperium_arcore.App.desktop" ]; then
                awk -v bin="$HOME/.local/bin/imperium-arcore" -v icn="$HOME/.local/share/icons/hicolor/256x256/apps/imperium-arcore.png" \
                    '{ if ($0 == "Exec=imperium-arcore") print "Exec=" bin; else if ($0 == "Icon=imperium-arcore") print "Icon=" icn; else print $0 }' \
                    "${stage}/io.github.imperium_arcore.App.desktop" > "$HOME/.local/share/applications/io.github.imperium_arcore.App.desktop"
            fi
            rm -rf "${stage}"
            return 0
        fi
        if [ "$target" = "tui" ] && [ -f "${stage}/imperium-arcore-tui" ]; then
            install -Dm755 "${stage}/imperium-arcore-tui" "$HOME/.local/bin/imperium-arcore-tui"
            if [ -f "${stage}/imperium-arcore.png" ]; then
                install -Dm644 "${stage}/imperium-arcore.png" "$HOME/.local/share/icons/hicolor/256x256/apps/imperium-arcore.png"
            fi
            if [ -f "${stage}/imperium-arcore-tui.desktop" ]; then
                awk -v bin="$HOME/.local/bin/imperium-arcore-tui" -v icn="$HOME/.local/share/icons/hicolor/256x256/apps/imperium-arcore.png" \
                    '{ if ($0 == "Exec=imperium-arcore-tui") print "Exec=" bin; else if ($0 == "Icon=imperium-arcore") print "Icon=" icn; else print $0 }' \
                    "${stage}/imperium-arcore-tui.desktop" > "$HOME/.local/share/applications/imperium-arcore-tui.desktop"
            fi
            rm -rf "${stage}"
            return 0
        fi
    fi
    rm -rf "${stage}"
    return 1
}

IS_LOCAL=0
if [ -f "./Cargo.toml" ] && [ -d "./packaging" ]; then
    WORK_DIR="$(pwd)"
    IS_LOCAL=1
elif [ -n "${BASH_SOURCE[0]:-}" ] && [ -f "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/Cargo.toml" ]; then
    WORK_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
    IS_LOCAL=1
fi

install_from_source() {
    local target="$1"
    if [ "$IS_LOCAL" -eq 0 ]; then
        if [ -z "$TMP_DIR" ]; then
            TMP_DIR="$(mktemp -d)"
            git clone --depth 1 "$REPO_URL" "$TMP_DIR/Imperium-Arcore"
            WORK_DIR="$TMP_DIR/Imperium-Arcore"
        fi
    fi
    cd "$WORK_DIR"
    if [ -f "assets/imperium-arcore.png" ]; then
        install -Dm644 "assets/imperium-arcore.png" "$HOME/.local/share/icons/hicolor/256x256/apps/imperium-arcore.png"
    fi
    case "$target" in
        gui)
            cargo build --release --no-default-features --features gui --bin imperium-arcore
            install -Dm755 "target/release/imperium-arcore" "$HOME/.local/bin/imperium-arcore"
            awk -v bin="$HOME/.local/bin/imperium-arcore" -v icn="$HOME/.local/share/icons/hicolor/256x256/apps/imperium-arcore.png" \
                '{ if ($0 == "Exec=imperium-arcore") print "Exec=" bin; else if ($0 == "Icon=imperium-arcore") print "Icon=" icn; else print $0 }' \
                packaging/io.github.imperium_arcore.App.desktop > "$HOME/.local/share/applications/io.github.imperium_arcore.App.desktop"
            ;;
        tui)
            cargo build --release --no-default-features --features tui --bin imperium-arcore-tui
            install -Dm755 "target/release/imperium-arcore-tui" "$HOME/.local/bin/imperium-arcore-tui"
            awk -v bin="$HOME/.local/bin/imperium-arcore-tui" -v icn="$HOME/.local/share/icons/hicolor/256x256/apps/imperium-arcore.png" \
                '{ if ($0 == "Exec=imperium-arcore-tui") print "Exec=" bin; else if ($0 == "Icon=imperium-arcore") print "Icon=" icn; else print $0 }' \
                packaging/imperium-arcore-tui.desktop > "$HOME/.local/share/applications/imperium-arcore-tui.desktop"
            ;;
        all)
            cargo build --release --bins
            install -Dm755 "target/release/imperium-arcore" "$HOME/.local/bin/imperium-arcore"
            install -Dm755 "target/release/imperium-arcore-tui" "$HOME/.local/bin/imperium-arcore-tui"
            awk -v bin="$HOME/.local/bin/imperium-arcore" -v icn="$HOME/.local/share/icons/hicolor/256x256/apps/imperium-arcore.png" \
                '{ if ($0 == "Exec=imperium-arcore") print "Exec=" bin; else if ($0 == "Icon=imperium-arcore") print "Icon=" icn; else print $0 }' \
                packaging/io.github.imperium_arcore.App.desktop > "$HOME/.local/share/applications/io.github.imperium_arcore.App.desktop"
            awk -v bin="$HOME/.local/bin/imperium-arcore-tui" -v icn="$HOME/.local/share/icons/hicolor/256x256/apps/imperium-arcore.png" \
                '{ if ($0 == "Exec=imperium-arcore-tui") print "Exec=" bin; else if ($0 == "Icon=imperium-arcore") print "Icon=" icn; else print $0 }' \
                packaging/imperium-arcore-tui.desktop > "$HOME/.local/share/applications/imperium-arcore-tui.desktop"
            ;;
    esac
}

refresh_desktop_caches() {
    command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" >/dev/null 2>&1 || true
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$HOME/.local/share/applications" >/dev/null 2>&1 || true
}

case "$MODE" in
    gui)
        if [ "$IS_LOCAL" -eq 0 ] && download_prebuilt gui; then
            echo "Installed prebuilt imperium-arcore (GUI) to ~/.local/bin."
        else
            install_from_source gui
            echo "Installed imperium-arcore (GUI) to ~/.local/bin and ~/.local/share/applications."
        fi
        ;;
    tui)
        if [ "$IS_LOCAL" -eq 0 ] && download_prebuilt tui; then
            echo "Installed prebuilt imperium-arcore-tui (TUI) to ~/.local/bin."
        else
            install_from_source tui
            echo "Installed imperium-arcore-tui (TUI) to ~/.local/bin and ~/.local/share/applications."
        fi
        ;;
    all)
        if [ "$IS_LOCAL" -eq 0 ] && download_prebuilt gui && download_prebuilt tui; then
            echo "Installed prebuilt imperium-arcore (GUI) and imperium-arcore-tui (TUI) to ~/.local/bin."
        else
            install_from_source all
            echo "Installed imperium-arcore (GUI) and imperium-arcore-tui (TUI) to ~/.local/bin and ~/.local/share/applications."
        fi
        ;;
    *)
        echo "Usage: install.sh [all|gui|tui]"
        exit 1
        ;;
esac

refresh_desktop_caches

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$HOME/.local/share/applications" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1 && [ -d "$HOME/.local/share/icons/hicolor" ]; then
    gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" >/dev/null 2>&1 || true
fi

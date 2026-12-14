#!/usr/bin/env bash
set -euo pipefail

PROJECT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="$HOME/.local/bin"
APP_DIR="$HOME/.local/share/applications"
APP_ID="org.example.QuietPlayer"

if ! command -v cargo >/dev/null 2>&1; then
    echo "Помилка: Cargo не знайдено. Спочатку встанови Rust toolchain." >&2
    exit 1
fi

if ! command -v pkg-config >/dev/null 2>&1; then
    echo "Помилка: pkg-config не знайдено." >&2
    echo "Встанови залежності командою:" >&2
    echo "  sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev libasound2-dev" >&2
    exit 1
fi

if ! pkg-config --exists gtk4 libadwaita-1 gdk-pixbuf-2.0; then
    echo "Помилка: не знайдено GTK4, Libadwaita та/або GdkPixbuf development libraries." >&2
    echo "Встанови залежності командою:" >&2
    echo "  sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev libgdk-pixbuf-2.0-dev libasound2-dev" >&2
    exit 1
fi

cargo build --release --manifest-path "$PROJECT_DIR/Cargo.toml"

install -Dm755 "$PROJECT_DIR/target/release/quiet-audio-player" \
    "$BIN_DIR/quiet-audio-player"
mkdir -p "$APP_DIR"

cat > "$APP_DIR/$APP_ID.desktop" <<DESKTOP
[Desktop Entry]
Version=1.0
Type=Application
Name=Quiet Player
Comment=Minimal audio player
Exec="$BIN_DIR/quiet-audio-player" %f
TryExec=$BIN_DIR/quiet-audio-player
Icon=quiet_player
Terminal=false
StartupNotify=true
Categories=AudioVideo;Audio;Player;
MimeType=audio/mpeg;audio/flac;audio/ogg;audio/vorbis;audio/wav;audio/x-wav;audio/mp4;audio/aac;
DESKTOP

chmod 644 "$APP_DIR/$APP_ID.desktop"

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$APP_DIR" || true
fi

cat <<MSG

Quiet Player 0.3.15 встановлено.
Виконуваний файл: $BIN_DIR/quiet-audio-player
Ярлик:            $APP_DIR/$APP_ID.desktop
Іконка:           quiet_player

Панель керування: 60 px заввишки, ControlBox — 330 × 60 px; кнопки — 60 × 60 px.
Кнопки рівномірно розподілені по ControlBox.

Закрий попередній екземпляр Quiet Player перед запуском оновленої версії.
MSG

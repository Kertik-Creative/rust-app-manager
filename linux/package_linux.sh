#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
DIST_DIR="${SCRIPT_DIR}/build"
STAGE_DIR="${DIST_DIR}/rust-app-manager-0.1.0-linux-x86_64"
TAR_OUT="${DIST_DIR}/rust-app-manager-linux-x86_64.tar.gz"
SETUP_OUT="${DIST_DIR}/rust-app-manager-linux-setup.sh"

cd "${SCRIPT_DIR}"
cargo build --release

rm -rf "${STAGE_DIR}"
mkdir -p "${STAGE_DIR}"

cp -f "${SCRIPT_DIR}/target/release/rust-app-manager" "${STAGE_DIR}/rust-app-manager"
chmod 755 "${STAGE_DIR}/rust-app-manager"
cp -f "${REPO_DIR}/icons/rust-app-manager.png" "${STAGE_DIR}/rust-app-manager.png"

cat > "${STAGE_DIR}/rust-app-manager.desktop" << 'EOF'
[Desktop Entry]
Type=Application
Name=Rust App Manager
Comment=Desktop hub and updater for Kertik-Creative apps and Linux packages
Exec=__INSTALL_BIN__
Icon=rust-app-manager
Terminal=false
Categories=System;Utility;
StartupNotify=true
EOF

cat > "${STAGE_DIR}/install.sh" << 'EOF'
#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="${HOME}/.local/bin"
APPS_DIR="${HOME}/.local/share/applications"
ICONS_DIR="${HOME}/.local/share/icons/hicolor/512x512/apps"

UNINSTALL=false
LAUNCH=false
SILENT=false

for arg in "$@"; do
  case "$arg" in
    --uninstall) UNINSTALL=true ;;
    --launch) LAUNCH=true ;;
    --silent) SILENT=true ;;
  esac
done

if $UNINSTALL; then
  rm -f "${BIN_DIR}/rust-app-manager" \
        "${APPS_DIR}/rust-app-manager.desktop" \
        "${ICONS_DIR}/rust-app-manager.png"
  command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "${APPS_DIR}" || true
  $SILENT || echo "Uninstalled Rust App Manager."
  exit 0
fi

mkdir -p "${BIN_DIR}" "${APPS_DIR}" "${ICONS_DIR}"
install -m 755 "${SCRIPT_DIR}/rust-app-manager" "${BIN_DIR}/rust-app-manager"
install -m 644 "${SCRIPT_DIR}/rust-app-manager.png" "${ICONS_DIR}/rust-app-manager.png"
sed "s|__INSTALL_BIN__|${BIN_DIR}/rust-app-manager|g" "${SCRIPT_DIR}/rust-app-manager.desktop" > "${APPS_DIR}/rust-app-manager.desktop"
chmod 644 "${APPS_DIR}/rust-app-manager.desktop"
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "${APPS_DIR}" || true

$SILENT || echo "Installed Rust App Manager to ${BIN_DIR}/rust-app-manager"
if $LAUNCH; then
  nohup "${BIN_DIR}/rust-app-manager" >/dev/null 2>&1 &
fi
EOF
chmod 755 "${STAGE_DIR}/install.sh"

tar -C "${DIST_DIR}" -czf "${TAR_OUT}" "rust-app-manager-0.1.0-linux-x86_64"

cat > "${SETUP_OUT}" << 'EOF'
#!/usr/bin/env bash
set -euo pipefail
for arg in "$@"; do
  if [[ "$arg" == "--uninstall" ]]; then
    rm -f "${HOME}/.local/bin/rust-app-manager" \
          "${HOME}/.local/share/applications/rust-app-manager.desktop" \
          "${HOME}/.local/share/icons/hicolor/512x512/apps/rust-app-manager.png"
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "${HOME}/.local/share/applications" || true
    echo "Uninstalled Rust App Manager."
    exit 0
  fi
done
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
ARCHIVE_LINE="$(awk '/^__ARCHIVE_BELOW__$/{print NR + 1; exit 0; }' "$0")"
tail -n +"${ARCHIVE_LINE}" "$0" | tar -xz -C "${TMP}"
"${TMP}/rust-app-manager-0.1.0-linux-x86_64/install.sh" "$@"
exit 0
__ARCHIVE_BELOW__
EOF
cat "${TAR_OUT}" >> "${SETUP_OUT}"
chmod 755 "${SETUP_OUT}"

echo "Built Linux artifacts:"
ls -lh "${TAR_OUT}" "${SETUP_OUT}"

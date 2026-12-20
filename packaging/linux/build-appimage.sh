#!/usr/bin/env bash
set -euo pipefail

BINARY_PATH="${1:-${BINARY_PATH:-}}"
OUTPUT_PATH="${2:-${OUTPUT_PATH:-}}"
DESKTOP_FILE="${3:-${DESKTOP_FILE:-packaging/linux/i-love-studying.desktop}}"
ICON_FILE="${4:-${ICON_FILE:-assets/icons/icon-128.png}}"
TOOLS_DIR="${5:-${APPIMAGE_TOOLS_DIR:-dist/tools}}"

if [[ -z "${BINARY_PATH}" || -z "${OUTPUT_PATH}" ]]; then
  echo "Usage: $0 <binary-path> <output-appimage-path> [desktop-file] [icon-file] [tools-dir]" >&2
  exit 1
fi

if [[ ! -x "${BINARY_PATH}" ]]; then
  echo "Binary not found or not executable: ${BINARY_PATH}" >&2
  exit 1
fi

if [[ ! -f "${DESKTOP_FILE}" ]]; then
  echo "Desktop file not found: ${DESKTOP_FILE}" >&2
  exit 1
fi

if [[ ! -f "${ICON_FILE}" ]]; then
  echo "Icon file not found: ${ICON_FILE}" >&2
  exit 1
fi

MULTIARCH="$(dpkg-architecture -qDEB_HOST_MULTIARCH 2>/dev/null || echo x86_64-linux-gnu)"
APPDIR="dist/AppDir"
ICON_STAGE="dist/i-love-studying.png"

mkdir -p "${TOOLS_DIR}" "$(dirname "${OUTPUT_PATH}")" "dist"
TOOLS_DIR="$(cd "${TOOLS_DIR}" && pwd)"
BINARY_PATH="$(cd "$(dirname "${BINARY_PATH}")" && pwd)/$(basename "${BINARY_PATH}")"
OUTPUT_DIR="$(cd "$(dirname "${OUTPUT_PATH}")" && pwd)"
OUTPUT_PATH="${OUTPUT_DIR}/$(basename "${OUTPUT_PATH}")"
DESKTOP_FILE="$(cd "$(dirname "${DESKTOP_FILE}")" && pwd)/$(basename "${DESKTOP_FILE}")"
ICON_FILE="$(cd "$(dirname "${ICON_FILE}")" && pwd)/$(basename "${ICON_FILE}")"

download_tool() {
  local name="$1"
  local url="$2"
  local dest="${TOOLS_DIR}/${name}"
  if [[ ! -x "${dest}" ]]; then
    echo "Downloading ${name} from ${url}"
    curl -fsSL --retry 3 -o "${dest}" "${url}"
    chmod +x "${dest}"
  fi
}

download_tool \
  "linuxdeploy" \
  "https://github.com/linuxdeploy/linuxdeploy/releases/download/continuous/linuxdeploy-x86_64.AppImage"
download_tool \
  "linuxdeploy-plugin-appimage" \
  "https://github.com/linuxdeploy/linuxdeploy-plugin-appimage/releases/download/continuous/linuxdeploy-plugin-appimage-x86_64.AppImage"
download_tool \
  "linuxdeploy-plugin-gtk.sh" \
  "https://raw.githubusercontent.com/linuxdeploy/linuxdeploy-plugin-gtk/master/linuxdeploy-plugin-gtk.sh"

export PATH="${TOOLS_DIR}:${PATH}"

rm -rf "${APPDIR}"
mkdir -p "${APPDIR}/usr/lib/webkit2gtk-4.1" \
  "${APPDIR}/usr/lib/gio/modules" \
  "${APPDIR}/usr/lib/gstreamer-1.0" \
  "${APPDIR}/usr/libexec/gstreamer-1.0"

cp -f "${ICON_FILE}" "${ICON_STAGE}"
if [[ -f "LICENSE" ]]; then
  mkdir -p "${APPDIR}/usr/share/licenses/i-love-studying"
  cp -f "LICENSE" "${APPDIR}/usr/share/licenses/i-love-studying/LICENSE"
fi

# Stage WebKitGTK 4.1 helper processes and injected bundle.
WEBKIT_DIR=""
for candidate in "/usr/lib/${MULTIARCH}/webkit2gtk-4.1" "/usr/libexec/webkit2gtk-4.1"; do
  if [[ -d "${candidate}" ]]; then
    WEBKIT_DIR="${candidate}"
    break
  fi
done
if [[ -z "${WEBKIT_DIR}" ]]; then
  echo "Failed to locate webkit2gtk-4.1 helper directory" >&2
  exit 1
fi

for helper in WebKitWebProcess WebKitNetworkProcess; do
  if [[ ! -f "${WEBKIT_DIR}/${helper}" ]]; then
    echo "Missing required WebKit helper: ${WEBKIT_DIR}/${helper}" >&2
    exit 1
  fi
  cp -a "${WEBKIT_DIR}/${helper}" "${APPDIR}/usr/lib/webkit2gtk-4.1/${helper}"
  chmod +x "${APPDIR}/usr/lib/webkit2gtk-4.1/${helper}"
done

if [[ -f "${WEBKIT_DIR}/WebKitGPUProcess" ]]; then
  cp -a "${WEBKIT_DIR}/WebKitGPUProcess" "${APPDIR}/usr/lib/webkit2gtk-4.1/WebKitGPUProcess"
  chmod +x "${APPDIR}/usr/lib/webkit2gtk-4.1/WebKitGPUProcess"
fi

if [[ -d "${WEBKIT_DIR}/injected-bundle" ]]; then
  cp -a "${WEBKIT_DIR}/injected-bundle" "${APPDIR}/usr/lib/webkit2gtk-4.1/injected-bundle"
fi

# Stage GIO modules (glib-networking TLS support for HTTPS).
GIO_SRC="/usr/lib/${MULTIARCH}/gio/modules"
if [[ ! -d "${GIO_SRC}" ]]; then
  echo "Missing GIO modules directory: ${GIO_SRC}" >&2
  exit 1
fi
cp -a "${GIO_SRC}/." "${APPDIR}/usr/lib/gio/modules/"
if [[ ! -f "${APPDIR}/usr/lib/gio/modules/libgiognutls.so" ]]; then
  echo "Missing required TLS module: libgiognutls.so (install glib-networking)" >&2
  exit 1
fi

# Stage GStreamer 1.0 plugins and plugin scanner for HTML5 video playback.
GST_SRC="/usr/lib/${MULTIARCH}/gstreamer-1.0"
if [[ ! -d "${GST_SRC}" ]]; then
  echo "Missing GStreamer plugins directory: ${GST_SRC}" >&2
  exit 1
fi
cp -a "${GST_SRC}"/*.so "${APPDIR}/usr/lib/gstreamer-1.0/"

GST_SCANNER_SRC=""
for candidate in \
  "/usr/lib/${MULTIARCH}/gstreamer1.0/gstreamer-1.0/gst-plugin-scanner" \
  "/usr/libexec/gstreamer-1.0/gst-plugin-scanner"; do
  if [[ -x "${candidate}" ]]; then
    GST_SCANNER_SRC="${candidate}"
    break
  fi
done
if [[ -z "${GST_SCANNER_SRC}" ]]; then
  echo "Failed to locate gst-plugin-scanner" >&2
  exit 1
fi
cp -a "${GST_SCANNER_SRC}" "${APPDIR}/usr/libexec/gstreamer-1.0/gst-plugin-scanner"
chmod +x "${APPDIR}/usr/libexec/gstreamer-1.0/gst-plugin-scanner"

# Pass 1: deploy runtime dependencies and GTK assets without packing yet.
DEPLOY_DEPS_ARGS=(
  --deploy-deps-only "${APPDIR}/usr/lib/webkit2gtk-4.1/WebKitWebProcess"
  --deploy-deps-only "${APPDIR}/usr/lib/webkit2gtk-4.1/WebKitNetworkProcess"
  --deploy-deps-only "${APPDIR}/usr/lib/gio/modules"
  --deploy-deps-only "${APPDIR}/usr/lib/gstreamer-1.0"
  --deploy-deps-only "${APPDIR}/usr/libexec/gstreamer-1.0/gst-plugin-scanner"
)
if [[ -f "${APPDIR}/usr/lib/webkit2gtk-4.1/WebKitGPUProcess" ]]; then
  DEPLOY_DEPS_ARGS+=(--deploy-deps-only "${APPDIR}/usr/lib/webkit2gtk-4.1/WebKitGPUProcess")
fi
if [[ -d "${APPDIR}/usr/lib/webkit2gtk-4.1/injected-bundle" ]] && \
  [[ -n "$(find "${APPDIR}/usr/lib/webkit2gtk-4.1/injected-bundle" -mindepth 1 -print -quit)" ]]; then
  DEPLOY_DEPS_ARGS+=(--deploy-deps-only "${APPDIR}/usr/lib/webkit2gtk-4.1/injected-bundle")
fi

DEPLOY_GTK_VERSION=3 \
NO_STRIP=true \
APPIMAGE_EXTRACT_AND_RUN=1 \
linuxdeploy \
  --appdir "${APPDIR}" \
  --executable "${BINARY_PATH}" \
  --desktop-file "${DESKTOP_FILE}" \
  --icon-file "${ICON_STAGE}" \
  "${DEPLOY_DEPS_ARGS[@]}" \
  --plugin gtk

# Prune host ABI, GPU/display-server, and unused appindicator libraries so the
# AppImage cleanly uses host drivers and avoids EGL/Wayland mismatches.
PRUNE_PATTERNS=(
  "libwayland-client.so*"
  "libwayland-cursor.so*"
  "libwayland-egl.so*"
  "libwayland-server.so*"
  "libEGL*.so*"
  "libGL*.so*"
  "libGLX*.so*"
  "libGLdispatch*.so*"
  "libOpenGL*.so*"
  "libGLES*.so*"
  "libvulkan.so*"
  "libdrm*.so*"
  "libgbm.so*"
  "libX11.so*"
  "libX11-xcb.so*"
  "libxcb.so*"
  "libasound.so*"
  "libc.so*"
  "libm.so*"
  "libdl.so*"
  "libpthread.so*"
  "librt.so*"
  "libresolv.so*"
  "libstdc++.so*"
  "libgcc_s.so*"
  "libnss_*.so*"
  "libayatana-appindicator3.so*"
  "libappindicator3.so*"
)
for pattern in "${PRUNE_PATTERNS[@]}"; do
  find "${APPDIR}/usr/lib" -maxdepth 1 -name "${pattern}" -delete
done

# Preserve native X11/Wayland backend detection implemented in ils-app.
if [[ -f "${APPDIR}/apprun-hooks/linuxdeploy-plugin-gtk.sh" ]]; then
  sed -i -E '/^[[:space:]]*export[[:space:]]+GDK_BACKEND=/d' \
    "${APPDIR}/apprun-hooks/linuxdeploy-plugin-gtk.sh"
fi

mkdir -p "${APPDIR}/apprun-hooks"
cat > "${APPDIR}/apprun-hooks/ils-webkit-gstreamer.sh" <<'EOF'
export WEBKIT_EXEC_PATH="${APPDIR}/usr/lib/webkit2gtk-4.1"
export WEBKIT_INJECTED_BUNDLE_PATH="${APPDIR}/usr/lib/webkit2gtk-4.1/injected-bundle"
export GIO_MODULE_DIR="${APPDIR}/usr/lib/gio/modules"
export GST_PLUGIN_SYSTEM_PATH_1_0="${APPDIR}/usr/lib/gstreamer-1.0"
export GST_PLUGIN_SCANNER="${APPDIR}/usr/libexec/gstreamer-1.0/gst-plugin-scanner"
export GST_REGISTRY_FORK="no"
export WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS="${WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS:-1}"
EOF

# Pass 2: pack final AppImage.
rm -f "${OUTPUT_PATH}"
ARCH=x86_64 \
OUTPUT="${OUTPUT_PATH}" \
APPIMAGE_EXTRACT_AND_RUN=1 \
linuxdeploy-plugin-appimage --appdir "${APPDIR}"
chmod +x "${OUTPUT_PATH}"

# Self-verification gate: extract and verify layout, pruned libs, and ldd resolution.
VERIFY_DIR="$(mktemp -d)"
trap 'rm -rf "${VERIFY_DIR}"' EXIT
(
  cd "${VERIFY_DIR}"
  APPIMAGE_EXTRACT_AND_RUN=1 "${OUTPUT_PATH}" --appimage-extract >/dev/null
)
ROOT="${VERIFY_DIR}/squashfs-root"

REQUIRED_FILES=(
  "usr/bin/i-love-studying"
  "usr/lib/libwebkit2gtk-4.1.so.0"
  "usr/lib/libgtk-3.so.0"
  "usr/lib/webkit2gtk-4.1/WebKitWebProcess"
  "usr/lib/webkit2gtk-4.1/WebKitNetworkProcess"
  "usr/lib/gio/modules/libgiognutls.so"
  "usr/libexec/gstreamer-1.0/gst-plugin-scanner"
  "apprun-hooks/ils-webkit-gstreamer.sh"
)
for rel in "${REQUIRED_FILES[@]}"; do
  if [[ ! -e "${ROOT}/${rel}" ]]; then
    echo "Verification failed: missing ${rel} in AppImage" >&2
    exit 1
  fi
done

if [[ -z "$(find "${ROOT}/usr/lib/gstreamer-1.0" -maxdepth 1 -name '*.so' -print -quit)" ]]; then
  echo "Verification failed: no GStreamer plugins found in AppImage" >&2
  exit 1
fi

FORBIDDEN_PATTERNS=(
  "libwayland-client.so*"
  "libEGL.so*"
  "libGL.so*"
  "libvulkan.so*"
  "libc.so*"
  "libstdc++.so*"
  "libayatana-appindicator3.so*"
  "libappindicator3.so*"
)
for pattern in "${FORBIDDEN_PATTERNS[@]}"; do
  matches="$(find "${ROOT}/usr/lib" -maxdepth 1 -name "${pattern}")"
  if [[ -n "${matches}" ]]; then
    echo "Verification failed: forbidden host library bundled:" >&2
    echo "${matches}" >&2
    exit 1
  fi
done

CHECK_BINS=(
  "${ROOT}/usr/bin/i-love-studying"
  "${ROOT}/usr/lib/webkit2gtk-4.1/WebKitWebProcess"
  "${ROOT}/usr/lib/webkit2gtk-4.1/WebKitNetworkProcess"
)
if [[ -f "${ROOT}/usr/lib/webkit2gtk-4.1/WebKitGPUProcess" ]]; then
  CHECK_BINS+=("${ROOT}/usr/lib/webkit2gtk-4.1/WebKitGPUProcess")
fi
for bin in "${CHECK_BINS[@]}"; do
  echo "Checking ldd for ${bin#"${ROOT}/"}:"
  ldd_out="$(LD_LIBRARY_PATH="${ROOT}/usr/lib" ldd "${bin}")"
  if grep -q 'not found' <<<"${ldd_out}"; then
    echo "Verification failed: unresolved shared libraries in ${bin#"${ROOT}/"}:" >&2
    grep 'not found' <<<"${ldd_out}" >&2
    exit 1
  fi
done

echo "AppImage built and verified: ${OUTPUT_PATH}"
ls -lh "${OUTPUT_PATH}"

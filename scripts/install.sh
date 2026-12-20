#!/usr/bin/env bash
set -euo pipefail

INSTALL_DIR="${TECTON_INSTALL_DIR:-${HOME}/.local/bin}"
VERSION="${TECTON_VERSION:-latest}"
REPO="chris-arsenault/tecton"

mkdir -p "${INSTALL_DIR}"

OS="$(uname -s)"
ARCH="$(uname -m)"
TARGET=""
case "${OS}-${ARCH}" in
  Linux-x86_64) TARGET="x86_64-unknown-linux-gnu" ;;
  Linux-aarch64|Linux-arm64) TARGET="aarch64-unknown-linux-gnu" ;;
  Darwin-arm64|Darwin-aarch64) TARGET="aarch64-apple-darwin" ;;
esac

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "${TMP_DIR}"' EXIT

if [[ -n "${TARGET}" ]]; then
  if [[ "${VERSION}" == "latest" ]]; then
    BASE_URL="https://github.com/${REPO}/releases/latest/download"
  else
    BASE_URL="https://github.com/${REPO}/releases/download/${VERSION}"
  fi
  ARCHIVE="tecton-${TARGET}.tar.gz"
  if curl --proto '=https' --tlsv1.2 -fsSL "${BASE_URL}/${ARCHIVE}" -o "${TMP_DIR}/${ARCHIVE}" 2>/dev/null \
    && curl --proto '=https' --tlsv1.2 -fsSL "${BASE_URL}/SHA256SUMS" -o "${TMP_DIR}/SHA256SUMS" 2>/dev/null; then
    EXPECTED="$(awk -v f="${ARCHIVE}" '$2 == f { print $1 }' "${TMP_DIR}/SHA256SUMS")"
    if [[ -n "${EXPECTED}" ]]; then
      if command -v sha256sum >/dev/null 2>&1; then
        ACTUAL="$(sha256sum "${TMP_DIR}/${ARCHIVE}" | awk '{ print $1 }')"
      else
        ACTUAL="$(shasum -a 256 "${TMP_DIR}/${ARCHIVE}" | awk '{ print $1 }')"
      fi
      if [[ "${ACTUAL}" != "${EXPECTED}" ]]; then
        echo "SHA-256 mismatch for ${ARCHIVE}" >&2
        exit 1
      fi
      tar -xzf "${TMP_DIR}/${ARCHIVE}" -C "${TMP_DIR}"
      install -m 0755 "${TMP_DIR}/tecton" "${INSTALL_DIR}/tecton"
      echo "Installed tecton (${VERSION}) to ${INSTALL_DIR}/tecton"
      exit 0
    fi
  fi
fi

echo "Prebuilt release not found for ${OS}-${ARCH} (${VERSION}); building via cargo install..."
cargo install --git "https://github.com/${REPO}.git" --locked --force --root "$(dirname "${INSTALL_DIR}")"
echo "Installed tecton to ${INSTALL_DIR}/tecton"

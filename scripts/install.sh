#!/bin/sh
set -eu

REPOSITORY="shehab299/Rusty"
INSTALL_DIR=${DUMBASS_INSTALL_DIR:-"${HOME}/.local/bin"}

fail() {
    printf 'dumbass installer: %s\n' "$*" >&2
    exit 1
}

command -v curl >/dev/null 2>&1 || fail "curl is required"
command -v tar >/dev/null 2>&1 || fail "tar is required"

os=$(uname -s)
arch=$(uname -m)
case "$os/$arch" in
    Linux/x86_64|Linux/amd64)
        target="x86_64-unknown-linux-gnu"
        ;;
    Linux/aarch64|Linux/arm64)
        target="aarch64-unknown-linux-gnu"
        ;;
    Darwin/x86_64)
        target="x86_64-apple-darwin"
        ;;
    Darwin/arm64|Darwin/aarch64)
        target="aarch64-apple-darwin"
        ;;
    *)
        fail "unsupported platform: $os $arch"
        ;;
esac

archive="dumbass-${target}.tar.gz"
if [ -n "${DUMBASS_VERSION:-}" ]; then
    version=$DUMBASS_VERSION
    case "$version" in
        v*) ;;
        *) version="v${version}" ;;
    esac
    release_url="https://github.com/${REPOSITORY}/releases/download/${version}"
else
    release_url="https://github.com/${REPOSITORY}/releases/latest/download"
fi

tmp_dir=$(mktemp -d)
trap 'rm -rf "$tmp_dir"' EXIT HUP INT TERM

printf 'Downloading Dumbass (%s)\n' "$target"
curl --fail --silent --show-error --location \
    --proto '=https' --tlsv1.2 \
    "${release_url}/${archive}" -o "${tmp_dir}/${archive}" \
    || fail "could not download ${archive}; check that a release exists for this platform"
curl --fail --silent --show-error --location \
    --proto '=https' --tlsv1.2 \
    "${release_url}/checksums.txt" -o "${tmp_dir}/checksums.txt" \
    || fail "could not download release checksums"

expected=$(awk -v file="$archive" '$2 == file || substr($2, 2) == file { print $1; exit }' \
    "${tmp_dir}/checksums.txt")
[ -n "$expected" ] || fail "no checksum found for ${archive}"

if command -v sha256sum >/dev/null 2>&1; then
    actual=$(sha256sum "${tmp_dir}/${archive}" | awk '{ print $1 }')
elif command -v shasum >/dev/null 2>&1; then
    actual=$(shasum -a 256 "${tmp_dir}/${archive}" | awk '{ print $1 }')
else
    fail "sha256sum or shasum is required to verify the download"
fi
[ "$actual" = "$expected" ] || fail "checksum verification failed"

tar -xzf "${tmp_dir}/${archive}" -C "$tmp_dir" dumbass \
    || fail "release archive does not contain the dumbass executable"

mkdir -p "$INSTALL_DIR"
install -m 755 "${tmp_dir}/dumbass" "${INSTALL_DIR}/dumbass"

printf 'Installed Dumbass to %s/dumbass\n' "$INSTALL_DIR"
case ":${PATH}:" in
    *":${INSTALL_DIR}:"*) ;;
    *) printf 'Add %s to your PATH to run dumbass.\n' "$INSTALL_DIR" ;;
esac

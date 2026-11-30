#!/bin/sh
set -eu

fail() {
    printf 'release: %s\n' "$*" >&2
    exit 1
}

usage() {
    printf 'Usage: %s <patch|minor|major>\n' "$0" >&2
    exit 2
}

[ "$#" -eq 1 ] || usage
bump=$1
case "$bump" in
    patch|minor|major) ;;
    *) usage ;;
esac

command -v git >/dev/null 2>&1 || fail "git is required"
command -v cargo >/dev/null 2>&1 || fail "cargo is required"
command -v python3 >/dev/null 2>&1 || fail "python3 is required"

root=$(git rev-parse --show-toplevel 2>/dev/null) || fail "run this inside the repository"
cd "$root"

if [ -n "$(git status --porcelain)" ]; then
    fail "working tree must be clean; commit or stash changes first"
fi

branch=$(git symbolic-ref --quiet --short HEAD) || fail "check out a branch before releasing"
remote=$(git config "branch.${branch}.remote" || true)
[ -n "$remote" ] || fail "branch '$branch' has no configured push remote"

next_version=$(python3 - "$bump" <<'PY'
import re
import sys
import tomllib
from pathlib import Path

bump = sys.argv[1]
manifest = Path("Cargo.toml")
data = tomllib.loads(manifest.read_text())
current = data["package"]["version"]
match = re.fullmatch(r"(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)", current)
if not match:
    raise SystemExit(
        f"release: expected a stable SemVer version (MAJOR.MINOR.PATCH), got {current!r}"
    )

major, minor, patch = map(int, match.groups())
if bump == "major":
    major, minor, patch = major + 1, 0, 0
elif bump == "minor":
    minor, patch = minor + 1, 0
else:
    patch += 1

print(f"{major}.{minor}.{patch}")
PY
) || fail "could not calculate the next version"

tag="v${next_version}"
if git rev-parse --verify --quiet "refs/tags/${tag}" >/dev/null; then
    fail "tag ${tag} already exists"
fi

printf 'Release Sandeed %s from branch %s on remote %s? [y/N] ' \
    "$tag" "$branch" "$remote"
IFS= read -r answer || answer=
case "$answer" in
    y|Y|yes|YES|Yes) ;;
    *) printf 'Release cancelled.\n'; exit 0 ;;
esac

python3 - "$next_version" <<'PY'
import re
import sys
from pathlib import Path

manifest = Path("Cargo.toml")
text = manifest.read_text()
updated, count = re.subn(
    r'(?m)^(\[package\]\n(?:[^\n]*\n)*?version\s*=\s*)"[^"]+"',
    lambda match: f'{match.group(1)}"{sys.argv[1]}"',
    text,
    count=1,
)
if count != 1:
    raise SystemExit("release: could not update the package version in Cargo.toml")
manifest.write_text(updated)
PY

printf 'Updating Cargo.lock and running release checks...\n'
cargo check --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
git diff --check

git add Cargo.toml Cargo.lock
git commit -m "chore: release ${tag}"
git tag -a "$tag" -m "Sandeed ${tag}"
git push "$remote" "$branch" "$tag"

printf 'Pushed %s. GitHub Actions will build and publish the release.\n' "$tag"

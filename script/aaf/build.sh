#!/usr/bin/env bash
# Builds this fork's desktop app with its own CLI inside and installs it to ~/Applications (macOS).
#
#   script/aaf/build.sh             pull origin/dev, build, install
#   script/aaf/build.sh --no-pull   build the working tree as it is
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
NAME="OpenCode AAF"
OUT="$ROOT/packages/desktop/target/aaf"
APP="$OUT/$NAME.app"
DEST="$HOME/Applications/$NAME.app"
cd "$ROOT"

case "${1:-}" in
  "")
    [ "$(git branch --show-current)" = dev ] || { echo "Switch to dev first, or pass --no-pull." >&2; exit 1; }
    [ -z "$(git status --porcelain)" ] || { echo "Commit or stash your changes first, or pass --no-pull." >&2; exit 1; }
    git pull --ff-only origin dev
    ;;
  --no-pull) ;;
  *) echo "usage: script/aaf/build.sh [--no-pull]" >&2; exit 2 ;;
esac

# Upstream pins Bun in package.json and Rust in packages/desktop/rust-toolchain.toml; follow both.
bun_version=$(sed -n 's/.*"packageManager": "bun@\([^"]*\)".*/\1/p' package.json)
[ -n "$bun_version" ] || { echo "No Bun version in package.json" >&2; exit 1; }
bun_dir="$HOME/.cache/opencode-aaf/bun-$bun_version"
[ -x "$bun_dir/node_modules/.bin/bun" ] || npm install --no-audit --no-fund --prefix "$bun_dir" "bun@$bun_version"
export PATH="$bun_dir/node_modules/.bin:/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
command -v rustup >/dev/null || { echo "Install Rust first: brew install rustup" >&2; exit 1; }

bun install --frozen-lockfile

# The "local" channel turns off the CLI's self-update (which would install the official CLI) and gives
# the fork its own service file and database. The app must look for that same service file.
(cd packages/cli && OPENCODE_CHANNEL=local bun run script/build.ts --single --skip-install --skip-web-ui)
CLI=$(ls "$ROOT"/packages/cli/dist/cli-darwin-*/bin/opencode)
CLI_VERSION=$("$CLI" --version | sed 's/.* v//')

(cd packages/desktop && \
  OPENCODE_RUNE_SERVICE_FILE=service-local.json \
  OPENCODE_RUNE_VERSION=0.0.1 \
  OPENCODE_RUNE_BUILD_CHANNEL=local \
  OPENCODE_RUNE_APP_NAME="$NAME" \
  OPENCODE_RUNE_PROFILE="${OPENCODE_RUNE_PROFILE:-release-thin}" \
  OPENCODE_RUNE_BUNDLE_CLI=0 \
  apps/desktop/scripts/build-app.sh "$OUT")

# build-app.sh would bundle the official CLI, which has no project chat: bundle the fork's.
cp "$CLI" "$APP/Contents/Resources/opencode-cli"
printf '%s\n' "$CLI_VERSION" > "$APP/Contents/Resources/opencode-cli.version"
codesign --force --sign - "$APP"
codesign --verify --deep --strict "$APP"

if pgrep -f "$DEST/Contents/MacOS/" >/dev/null; then
  echo "Built $APP, but $NAME is open. Quit it and run again with --no-pull to install." >&2
  exit 1
fi
mkdir -p "$HOME/Applications"
rm -rf "$DEST.new"
ditto "$APP" "$DEST.new"
rm -rf "$DEST"
mv "$DEST.new" "$DEST"
echo "Installed $DEST (server $CLI_VERSION, commit $(git rev-parse --short HEAD))"

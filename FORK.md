# OpenCode AAF

A fork of [anomalyco/opencode](https://github.com/anomalyco/opencode) that adds project chats and threads to the desktop app and server. It follows upstream's `dev` daily.

## Build and install (macOS)

```sh
script/aaf/build.sh
```

Pulls `dev`, builds the server and the desktop app, and installs `~/Applications/OpenCode AAF.app`. The app never updates itself, so a fix from upstream reaches it only through this script.

## Keeping the fork easy to merge

- Put new code in new files. In upstream's files, add only the line or two that calls it.
- `script/aaf/footprint.txt` lists every path that may differ from upstream. Adding an upstream file to it is a deliberate choice, made by a person and never by the sync.
- `script/aaf/check-footprint.sh` fails on any other difference.

## Daily sync

1. Start a branch from `origin/dev` and merge `upstream/dev` with a merge commit. Never rebase, squash or force-push.
2. Resolve conflicts by taking upstream's version and putting the fork's hook back on top. Never drop an upstream change to keep the fork's code compiling: adapt the fork's code. For lockfiles, take upstream's and regenerate (`bun install`; `cargo metadata` in `packages/desktop`).
3. All of these must pass:
   - `script/aaf/check-footprint.sh <merged upstream commit>`
   - `bun install --frozen-lockfile`
   - `bun typecheck` in `packages/core` and `packages/schema`
   - `bun test test/plugin/project-chat.test.ts test/location-layer.test.ts` in `packages/core`
   - `cargo check --locked -p opencode-desktop` in `packages/desktop`
4. Read the remaining diff against upstream in the files that conflicted. It must hold only the fork's hooks.
5. Merge into `dev` only when every step passed. Otherwise leave `dev` alone and report what failed.

The sync must not edit `footprint.txt`, weaken or skip a check, or change a test to make it pass unless upstream changed the behaviour it covers.

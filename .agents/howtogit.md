# BashMenu-RS Git, PR & Release Workflow (`howtogit.md`)

A step-by-step runbook covering the exact commands used to verify changes, merge feature PRs into `dev`, publish a versioned release to `main`, and sync `dev` afterward.

---

## Prerequisites

- **Git** and **GitHub CLI (`gh`)** authenticated (`gh auth status`).
- Always start from an up-to-date `dev` branch:
  ```bash
  git checkout dev
  git pull --ff-only origin dev
  git fetch --tags
  ```
- **Branch policy:** Never push directly to `dev` or `main`. All changes go through Pull Requests with green CI checks and squash-merges.

---

## Phase 1: Pre-Commit Verification Suite

Run these local checks before creating a branch or committing:

```bash
# 1. Formatting & lint (zero warnings enforced)
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings

# 2. Full workspace test suite
cargo test --workspace

# 3. Security audit
cargo audit

# 4. Shell script linting
shellcheck *.sh defaults/scripts/*.sh

# 5. Schema & locale parity validation
cargo run -p ymlcheck-cli -- -l locales/*.yml
cargo run -p ymlcheck-cli -- -t defaults/bashmenu.themes

# 6. Agent invariants file size guard (must be <= 24,000 bytes)
wc -c .agents/rules/invariants.md
```

Check `git status --short` and `git diff --stat` to confirm no accidental live-test edits (e.g., temporary changes in `defaults/bashmenu.{yml,mnu,themes}` or `defaults/notes.yml`) are left in the working tree. Stash or discard them if unintended:

```bash
# Stash unintended edits safely:
git stash push -m "local test edits" -- defaults/bashmenu.yml defaults/notes.yml

# Or discard them back to HEAD:
git checkout HEAD -- defaults/bashmenu.yml defaults/bashmenu.mnu defaults/bashmenu.themes
```

---

## Phase 2: Feature / Fix PR → `dev`

1. **Create a feature branch from `dev`:**
   ```bash
   git checkout -b feat/<short-descriptive-name>
   ```
2. **Stage and commit with a Conventional Commit message:**
   ```bash
   git add -A
   git commit -m "feat(scope): concise summary of changes"
   ```
3. **Push the branch and open a PR targeting `dev`:**
   ```bash
   git push -u origin feat/<short-descriptive-name>
   gh pr create --base dev \
     --title "feat(scope): concise summary of changes" \
     --body "## Summary
   - Bullet points describing what changed

   ## Verification
   - cargo fmt / clippy / test / shellcheck / ymlcheck"
   ```
4. **Watch CI checks until all 4 pass** (`Build, Test & Lint`, `Cross-Platform Check (windows-latest)`, `Cross-Platform Check (macos-latest)`, `ShellCheck Lint`):
   ```bash
   gh pr checks <PR_NUMBER> --watch
   ```
   > **Tip (transient GitHub Actions runner timeouts):** If a job (e.g., `macos-latest`) is cancelled due to runner acquisition capacity rather than a code error, inspect and re-run only failed jobs:
   > ```bash
   > gh pr checks <PR_NUMBER> --json name,state,bucket,link
   > gh run view <RUN_ID>
   > gh run rerun <RUN_ID> --failed
   > gh run watch <RUN_ID> --exit-status
   > ```
5. **Squash-merge into `dev`, delete the feature branch, and sync local `dev`:**
   ```bash
   gh pr merge <PR_NUMBER> --squash --delete-branch
   git checkout dev
   git pull --ff-only origin dev
   git branch -D feat/<short-descriptive-name> 2>/dev/null || true
   ```

---

## Phase 3: Version Release PR → `main` (e.g., `v0.1.12`)

This matches the automated `.github/workflows/weekly-release.yml` contract so merging into `main` automatically tags `vX.Y.Z` and runs `.github/workflows/release.yml` to build and publish all release tarballs and checksums.

### 3.1 Review commits since the last release

```bash
git checkout dev
git pull --ff-only origin dev
git fetch --tags

LAST_TAG=$(git tag --list 'v*.*.*' --sort=-v:refname | head -n 1)
echo "Last tag: $LAST_TAG"
git log "${LAST_TAG}..HEAD" --pretty=format:"%s"
```

> **Note:** Because `main` uses squash-merges and `dev` receives a separate sync commit (`chore(release): sync vX.Y.Z ...`), only include commits *after* the previous `chore(release): sync v...` commit when writing the new `CHANGELOG.md` section.

### 3.2 Bump version files

Update the following 5 files (example: `0.1.11` → `0.1.12` on `YYYY-MM-DD`):

1. **`Cargo.toml`** (`[workspace.package]`):
   ```toml
   version = "0.1.12"
   ```
2. **`assets/bashmenu.md`** (line 1):
   ```markdown
   # HA Bash Menu Specification & User Manual (v0.1.12)
   ```
3. **`assets/bashmenu.1`** (line 1):
   ```roff
   .TH BASHMENU 1 "YYYY-MM-DD" "v0.1.12" "HA Bash Menu Manual"
   ```
4. **`CHANGELOG.md`**:
   - Add `## [0.1.12] - YYYY-MM-DD` directly under `## [Unreleased]` with `### Added`, `### Fixed`, and `### Changed` bullets.
   - Update the comparison links at the bottom of `CHANGELOG.md`:
     ```markdown
     [Unreleased]: https://github.com/HappyAmos/bashmenu-rs/compare/v0.1.12...HEAD
     [0.1.12]: https://github.com/HappyAmos/bashmenu-rs/compare/v0.1.11...v0.1.12
     ```
5. **`Cargo.lock`** (regenerate workspace crate versions):
   ```bash
   cargo update --workspace
   ```

### 3.3 Push release branch and open Release PR to `main`

> **Critical:** The commit message and final squash-merge subject **must** start with `chore(release): prepare v` — this exact prefix is what triggers `tag-on-release-merge` in `.github/workflows/weekly-release.yml`.

```bash
git checkout -B release/v0.1.12
git add Cargo.toml Cargo.lock CHANGELOG.md assets/bashmenu.md assets/bashmenu.1
git commit -m "chore(release): prepare v0.1.12"
git push -u --force origin release/v0.1.12

gh pr create --base main --head release/v0.1.12 \
  --title "chore(release): prepare v0.1.12" \
  --body "Unscheduled release PR for **v0.1.12** (changes since \`v0.1.11\`).

Merging this PR will automatically tag \`v0.1.12\` and publish the GitHub Release via \`weekly-release.yml\` → \`release.yml\`."
```

### 3.4 Resolve squash-history conflicts with `origin/main` (if PR reports `CONFLICTING`)

Check whether the Release PR is cleanly mergeable:

```bash
gh pr view <RELEASE_PR> --json mergeable,mergeStateStatus
```

If `"mergeable": "CONFLICTING"` (common after prior squash-merges to `main`):

```bash
git fetch origin main
git merge --no-edit -s ort -X ours origin/main

# IMPORTANT: Inspect whether ort pulled in any unintended hunks from main:
git diff HEAD~1 --stat
git diff HEAD~1

# If any file changed unexpectedly (since release/vX.Y.Z from dev is authoritative),
# restore it from HEAD~1 and amend the merge commit so the tree matches HEAD~1 exactly:
git checkout HEAD~1 -- <any_unexpected_files>
git commit --amend --no-edit

git push origin release/v0.1.12
```

### 3.5 Watch CI and squash-merge Release PR into `main`

```bash
gh pr checks <RELEASE_PR> --watch

gh pr merge <RELEASE_PR> --squash --delete-branch \
  --subject "chore(release): prepare v0.1.12 (#<RELEASE_PR>)"
```

Verify that the automated tag and release build started:

```bash
gh run list --workflow weekly-release.yml --limit 3
```

---

## Phase 4: Sync Version Bump & Changelog Back to `dev`

Because the version bump and `CHANGELOG.md` entry were committed on `release/vX.Y.Z` → `main`, sync those 5 files back into `dev` so future development starts from `0.1.12`:

```bash
git checkout dev
git pull --ff-only origin dev
git fetch origin main
git branch -D release/v0.1.12 2>/dev/null || true

git checkout -b chore/sync-v0.1.12-to-dev
git checkout origin/main -- Cargo.toml Cargo.lock CHANGELOG.md assets/bashmenu.md assets/bashmenu.1
git commit -m "chore(release): sync v0.1.12 version bump and changelog to dev"
git push -u origin chore/sync-v0.1.12-to-dev

gh pr create --base dev \
  --title "chore(release): sync v0.1.12 version bump and changelog to dev" \
  --body "Syncs the \`v0.1.12\` version bump and \`CHANGELOG.md\` entry from \`main\` (#<RELEASE_PR>) back to \`dev\`."

gh pr checks <SYNC_PR> --watch
gh pr merge <SYNC_PR> --squash --delete-branch

# Final local sync (dev + new release tag)
git checkout dev
git pull --ff-only origin dev
git fetch --tags
git branch -D chore/sync-v0.1.12-to-dev 2>/dev/null || true
```

---

## Phase 5: Verify the Published GitHub Release

Once `Weekly Friday Release` finishes (typically ~3–4 minutes), confirm the tag and all release artifacts exist:

```bash
gh run list --workflow weekly-release.yml --limit 2
gh release view v0.1.12 --json tagName,url,assets --jq '{tag: .tagName, url: .url, assets: [.assets[].name]}'
```

Expected assets:
- `bashmenu-rs-v0.1.12-x86_64-unknown-linux-gnu.tar.gz` (+ `.sha256`)
- `bashmenu-rs-v0.1.12-x86_64-unknown-linux-musl.tar.gz` (+ `.sha256`)
- `bashmenu-rs-v0.1.12-aarch64-unknown-linux-gnu.tar.gz` (+ `.sha256`)
- `SHA256SUMS.txt`

# BashMenu-RS Git, PR & CI Workflow

## 1. `exp` → `dev` → `main` Three-Branch Model (`GH013`)
- **Branch Roles:**
  - `main` is the **stable release branch** (strictly tracks published `v*.*.*` releases; default branch for `git clone`).
  - `dev` is the **protected integration branch** where batches from `exp` (and Dependabot updates) merge via PR with full Linux/macOS/Windows CI before weekly release PRs to `main`.
  - `exp` is the **active day-to-day development target** (lightweight protection: blocks deletion and force-push; no GitHub Actions CI wait; Dependabot does not target `exp`). Direct pushes to `exp` are allowed after running fast local checks (`cargo fmt`, `cargo clippy`, `cargo doc`, fast tests, `ymlcheck`, `shellcheck`), and local release builds (`make release` / `./install.sh`) can be tested directly from `exp`.
- **Default Target (`exp`) vs. Promoting to `dev`:**
  - **Day-to-day work targets `exp` directly** so iteration is fast without waiting on GitHub macOS/Windows runner queues.
  - **Promote `exp` → `dev` only when the user is satisfied with the base in `exp`**: open a PR `exp` → `dev`, wait for all required CI checks to pass, squash-merge (`gh pr merge <PR> --squash` — merge commits are disabled on this repo, and **never** pass `--delete-branch` for `exp`), then fast-forward local `dev` and sync back into `exp` (`git checkout dev && git pull --ff-only origin dev && git checkout exp && git merge dev --no-edit && git push origin exp`).
- **No Direct Pushes to `main` or `dev`:** GitHub repository rules block direct pushes to both `main` and `dev`. Any merge into `dev` or `main` must go through a PR with green CI checks.
- **Standard PR Lifecycle:**
  1. Create a descriptive branch (e.g., `feat/...`, `fix/...`, `docs/...`) from up-to-date `origin/dev`.
  2. Commit changes (`git commit -m "..."`) and push (`git push -u origin <branch>`).
  3. Open a PR targeting `dev` (`gh pr create --base dev --head <branch> ...`).
  4. Watch CI checks (`gh pr checks <PR> --watch --interval 15`) until both `Build, Test & Lint` (`rust-app.yml`) and `ShellCheck Lint` (`shellcheck-app.yml`) pass.
  5. Squash-merge (`gh pr merge <PR> --squash`), delete the remote/local feature branch, and fast-forward local `dev` (`git checkout dev && git pull --ff-only origin dev`).
  6. **Desktop Notification:** After completing any PR/branch merge (and anytime the user asks to be notified when a task finishes), notify the user via `notify-send "Title here" "Your message here"` (best-effort; ignore if `notify-send` is unavailable on headless/non-Linux hosts).
- **Base Branch Drift:** If `origin/dev` advances while a PR is open, rebase the PR branch onto `origin/dev` (preserving any unrelated unstaged local edits), force-push with `--force-with-lease`, and re-verify checks before merging.
- **Issue Closure Timing:** Do not manually close GitHub issues when merging feature/fix PRs into `dev`. Keep issues open until the weekly Friday release PR merges `dev` → `main` so issue state reflects published releases.

## 2. GitHub Actions, Dependabot & CI Hygiene
- **SHA-Pinned Actions:** Pin all third-party GitHub Actions in `.github/workflows/*.yml` to full 40-char commit SHAs with version comments (e.g., `actions/checkout@<sha> # v7`) and declare least-privilege `permissions: contents: read`.
- **CI Concurrency:** Include `concurrency:` (`group: ${{ github.workflow }}-${{ github.ref }}`, `cancel-in-progress: ${{ github.ref != 'refs/heads/main' && github.ref != 'refs/heads/dev' }}`) on PR CI workflows so superseded runs auto-cancel without canceling `main` or `dev`.
- **Dependabot Grouping:** Keep `.github/dependabot.yml` configured with `target-branch: "dev"` and `groups:` for weekly Cargo minor/patch updates and GitHub Actions updates, leaving major Rust upgrades isolated.
- **Cross-Platform Matrix:** Keep `macos-latest` and `windows-latest` check/clippy jobs green alongside `ubuntu-latest` full test runs.
- **Weekly Friday Release PRs (`.github/workflows/weekly-release.yml`):** Never move published `v*.*.*` tags. Every Friday at `23:00 UTC` (6 PM EST / 7 PM EDT), the workflow inspects `dev` and opens/updates a `chore(release): prepare vX.Y.Z` PR into `main` if user-facing `feat`/`fix`/`perf`/`refactor` commits touching non-documentation files landed since the last tag (docs-only changes never trigger a version bump unless `force: true` is manually set). Merging that PR into `main` automatically tags `vX.Y.Z` and calls `release.yml` via `workflow_call`; afterward, sync the release version bump back to `dev`. Because GitHub prevents `GITHUB_TOKEN`-created PRs from auto-triggering `pull_request` CI checks, run `gh pr close <PR> && gh pr reopen <PR>` with a user token to start required checks on automated Release PRs.
- **Rolling Nightly Pre-Releases (`.github/workflows/nightly-release.yml`):** Automatically triggers on pushes to `dev` and can also be manually dispatched (`gh workflow run nightly-release.yml --ref main -f branch=dev`) to build the `x86_64-unknown-linux-musl` bundle and update the rolling `nightly` pre-release tag (consumed by `bm --update --nightly` and `get.sh --nightly`). Because `workflow_dispatch` reads the workflow file from **`main`**, fast-track any `.github/workflows/nightly-release.yml` packaging changes (such as adding a new binary) to `main` via a small PR before dispatching a Nightly build manually.
- **Docs-Only Fast-Track & Sync (`.github/workflows/rust-app.yml`, `.github/workflows/docs-sync.yml`):**
  - PRs touching **only** safe documentation paths (`*.md`, `*.txt`, `assets/bashmenu.1`, `assets/images/*`, `docs/*`, `assets/docs/*` — explicitly excluding `defaults/layouts/*.html` and `assets/imh_demo.html`) fast-track `Build, Test & Lint` in ~10 seconds and skip macOS/Windows runners.
  - To push docs straight to `main` without leaking unreleased `dev` code, branch from **`main`** (e.g., `docs/...`), open a PR into `main`, and squash-merge. On merge, `docs-sync.yml` automatically opens/updates a `chore/sync-docs-to-dev` PR into `dev` so branches stay aligned without overwriting unreleased `dev` work (close & reopen that bot PR to trigger its 10-second fast-track check).

## 3. Large Binary Asset Push Hygiene
- **Pre-Push Blob Check:** When modifying binary assets (GIFs, images, videos in `assets/`), inspect unpushed blobs before pushing (`git rev-list --objects origin/dev..HEAD`).
- **Squash Oversized Intermediates:** Never push unpushed commit history containing superseded large binaries or blobs >100 MB (which trigger HTTP 408 upload timeouts or GitHub size rejections). Squash unpushed asset commits so only the final optimized file is uploaded.

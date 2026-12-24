# TravelerScreenSaver: instructions for Claude

## Always

- **Build on the current version branch** (`0.2.0` and so on). Make no feature branches and suggest
  none. New version branches are made only by a release (below).
- **Version branches stay separate.** Never merge, or suggest merging, an older version branch into
  a newer one.
- **Stage files by name** (`git add <paths>`), never `git add -A`. Check `git status -s` first.
- **Push only when asked.** A release is asked for as a whole.
- **Use the latest stable Rust:** if the pin (`RUST_VERSION` in `check.yml` and `release.yml`) is
  behind `rustc --version`, raise the pin in both rather than changing code for the older one.
- **The first version number must stay at 255 or below**, as Windows installers require.

## "Release to GitHub"

Means every step below, in order, without stopping to ask in between, and without asking for the
next version number. Stop only if a step fails, and say which. A release is not done until it is
published and the next branch exists.

1. **Check.** The tree is clean but for what is meant to go. `cargo fmt --all --check`,
   `cargo clippy --all-targets -- -D warnings` and `cargo test` pass. `RUST_VERSION` in both
   workflows matches `rustc --version`.
2. **Merge the version branch into `main`** and push it as the release: `git switch main`,
   `git pull --ff-only`, `git merge --ff-only <version>`, `git push origin main`, then
   `git push origin main:release`. `main` is kept linear. The second push starts the **Release**
   workflow.
3. **Wait for both workflows** (`gh run list`, `gh run watch <id>`): **Release**, which drafts
   `TravelerScreenSaver v<version>`, and **Check** on `main`.
4. **Check the draft's assets and checksums** (the installer, the portable zip and
   `SHA256SUMS.txt`): download them into a new, empty folder under `target/` and run
   `sha256sum -c SHA256SUMS.txt` there. Don't run what was downloaded; delete that folder once
   the check has passed.
5. **Publish it:** `gh release edit v<version> --draft=false --latest`. Check the tag `v<version>`
   is on the pushed commit. Don't change a published release; raise the version instead.
6. **Start the next version branch** from `main`: `git switch -c <next> main`, where `<next>` is
   the next minor number unless told otherwise. Bump `version` in `Cargo.toml` (and `Cargo.lock`),
   commit as "Start X.Y.Z: bump the version" and push it (`git push -u origin <next>`).
7. **Move open pull requests** to the new branch: `gh pr list`, then
   `gh pr edit <number> --base <next>` for each.
8. **Delete the old version branch**, locally and on GitHub, if no open pull request targets it and
   all its commits are in `main`. GitHub's ruleset "No force push or deletion" (id 30358694) blocks
   deleting it for everyone: add that one branch to the ruleset's exclusions
   (`conditions.ref_name.exclude`, with
   `gh api -X PUT repos/CodeGator/TravelerScreenSaver/rulesets/30358694`), delete it
   (`git push origin --delete <old>`), and remove the exclusion again, even if deleting failed. If
   the permission system denies editing the exclusions, don't work around it: tell the user.
9. **Report** what was published (the link), the checksum and workflow results, which branch is
   current, and anything left undone.

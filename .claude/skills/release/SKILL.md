---
name: release
description: Walk the maintainer through a Prism release (built and published by GitHub Actions), one step at a time, with the conveyor belt in `cargo xtask release` (packaging/release/pipeline.json, progress in log/release/state.json). Use when they ask what to do next for a release or deploy ("배포 다음 뭐해?", "릴리즈 시작", "what's next for the release"), say a release step is finished ("완료했어", "done", "빌드 끝났어"), want to skip a step, go back, or start a new version.
---

# Prism release conveyor belt

The release is a fixed sequence of steps in `packaging/release/pipeline.json`. Progress lives in
`log/release/state.json` (local, never committed). **Only `cargo xtask release` reads or writes the
state.** Never edit state.json by hand and never mark a step done without running the command:
`done` runs the step's checks first, and that is the point of the belt.

Run cargo as `cargo`, or `~/.cargo/bin/cargo` if it isn't on PATH. Unset a stale `DEVELOPER_DIR`
if linking fails with "missing DEVELOPER_DIR path". Reply in the user's language (Korean for this
maintainer); command names, file paths and versions stay as they are.

## What to do for each request

**"What's next?" / "where are we?"**
1. `cargo xtask release status --json`.
2. If it errors with "no release in progress", ask which version to release (suggest the next
   patch/minor after `cargo xtask version`), then `cargo xtask release start X.Y.Z`.
3. Explain the current step plainly: what to do, where (RustRover run configuration or terminal),
   what "done" means. Show each command in its own ```bash block. Mention when a step is optional.
4. Offer to do the parts you can do yourself (running a script, a commit, a tag) — but ask before
   anything outward-facing (push, tag push, GitHub Release, publishing the feed).

**"Done!" / "완료했어"**
1. `cargo xtask release done` (add `--note "..."` with anything worth remembering, e.g. a skipped
   detail or a build number).
2. If a check fails, say exactly which one and what it found, and how to fix it; the step stays
   current. Don't retry in a loop and don't work around the check.
3. If it passes, the command prints the next step: explain that one (as above).

**"Skip this"** — only optional steps can be skipped: `cargo xtask release skip --note "why"`.
For a required step, explain why it matters instead.

**"Go back" / something went wrong in an earlier step** — `cargo xtask release back` reopens the
previous step (repeat to go further back).

**"Is it done?" without wanting to move on** — `cargo xtask release check`.

**New version while one is unfinished** — confirm with the user, then
`cargo xtask release start X.Y.Z --force`.

## Background the steps rely on

- **GitHub Actions does the release.** A push to `main` runs `Build` (build.yml): macOS Apple
  silicon (Developer ID signed, notarized, checked by "Verify signatures and notarization",
  embedded fonts) and Windows x64 (unsigned). Its `GitHub Release` job then, once per version
  (`[workspace.package] version` in Cargo.toml with no release yet), tags the built commit
  `v<version>`, publishes the GitHub Release with the packages (notes from
  `packaging/release/notes.md`) and, when the live feed doesn't report the version, signs
  `stable/latest.json` (with the changes.toml table) and pushes NK-Studio/prism-updates.
  Cloudflare serves it at https://prism-updates.a62201631.workers.dev/stable/latest.json.
- So the belt's local work is: version, changes.toml, push. The rest is waiting and checking.
  Never build release packages locally, never run `spctl`-style checks locally (the belt works on
  Windows too), and never create the release by hand unless a run predates the release job.
- The feed needs repository secrets `PRISM_UPDATE_SECRET_KEY` and `UPDATE_SITE_TOKEN`; without
  them the release still goes out and the feed is skipped with a warning. Rerun after setting
  them: `gh workflow run build.yml -R NK-Studio/prism --ref main`.
- Pushing: the default git credential on the Windows machine (`hykim-nk`) can't write to
  NK-Studio/prism; the `gh` account `NK-Studio` can. Ask before any push.
- Details: docs/releasing.md.

## Changing the belt

Steps, instructions and checks are data in `packaging/release/pipeline.json` (check kinds:
`cargoVersion`, `gitClean`, `files`, `command`, `urlJson`; `{version}` is substituted). Edit it
when the process changes; `cargo test -p xtask release` validates it.

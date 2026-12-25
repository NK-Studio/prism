# Releasing Prism

Releases are cut from `main`. Day-to-day work lands on `develop`; merging `develop` into `main`
and pushing runs the GitHub Actions `Build` workflow (`.github/workflows/build.yml`), which
builds the signed, notarized macOS Apple silicon package and the Windows x64 package. When the
version in `Cargo.toml` has no GitHub Release yet, the same run's `GitHub Release` job tags the
commit, publishes the release with those packages and publishes the in-app update feed. The
release belt (`cargo xtask release`, below under *Release checklist*) walks the local part
(version, changes, push) and checks each result. There is no `release` branch any more (retired 2026-11-18), and `release.yml` is
disabled.

This is Prism's implementation of the shared
[release playbook](release-playbook.md). User-facing names say **Prism**. Files, binaries
and ids stay lowercase (`prism-<version>-<platform>-<arch>.<ext>`, `com.nkstudio.prism`).

## Branches

| Branch | Use |
|---|---|
| `develop` | Everyday work. Pushes run no workflow. |
| `main` | What ships. Every push runs `Build`; release versions are tagged here. |

## Cutting a release

1. **Merge `develop` into `main`** with the work for this release.
2. **Bump the version** on `main`. The only place it lives is `[workspace.package] version`
   in the root `Cargo.toml`. Always use the xtask: it updates Prism's own crates in
   `Cargo.lock` and nothing else (a find-and-replace of the old version also hits third-party
   crates that happen to share it, and `cargo --locked` then fails in CI):

   ```sh
   cargo xtask version                 # prints the current version, e.g. 1.6.1
   cargo xtask version set 1.7.0       # or 1.7.0-rc.1; updates Cargo.toml and Cargo.lock
   ```

3. **Write what changed** in `packaging/release/changes.toml` (see *In-app updates*).
   Commit `Cargo.toml`, `Cargo.lock` and `changes.toml` with the version as the message
   (`1.7.0`) and push `main`.
4. **Wait for `Build`** on the version commit (about 15 to 25 minutes):
   `gh run list --workflow build.yml --limit 3`. Its `GitHub Release` job tags `v1.7.0`,
   publishes the release and, with the `PRISM_UPDATE_SECRET_KEY` and `UPDATE_SITE_TOKEN`
   repository secrets set, the update feed. Nothing to tag or upload by hand.
5. **Merge `main` back into `develop`** so the version bump is there too.

`cargo xtask release start X.Y.Z` walks these steps with checks (see *Release checklist*).

## The retired `release.yml`

`release.yml` (disabled) built every platform below and made a draft GitHub Release on each push
to the old `release` branch. It is kept for reference; the sections below still describe its
packaging scripts, which the `Build` workflow and local packaging share.

## What gets built

| Platform | Artifacts | Built on |
|---|---|---|
| macOS 11+ (universal: Apple silicon + Intel) | `prism-<v>-macos-universal.dmg`, `prism-cli-<v>-macos-universal.zip` | `macos-26` |
| Windows 10+ x64 | `prism-<v>-windows-x64.msi`, `prism-<v>-windows-x64-portable.zip` | `windows-latest` |
| Windows 10+ x86 (32-bit) | `prism-<v>-windows-x86.msi`, `prism-<v>-windows-x86-portable.zip` | `windows-latest` |
| FreeBSD 14 x86_64 | `prism-<v>-freebsd-x86_64.tar.gz` | FreeBSD 14.3 VM on `ubuntu-latest` |

Every binary reports its version, the commit and the build date: `prism --version`,
`prism-cli --version`, and *Help › About Prism*. CI sets `PRISM_BUILD_SHA` and
`PRISM_BUILD_DATE`, and `crates/engine/src/build_info.rs` reads them at compile time. A plain
`cargo build` doesn't set them and reports `0.2.0 (dev build)`.

Every desktop build job (macOS, Windows, FreeBSD) also checks out [craft-fonts](https://github.com/storytold/craft-fonts)
at the commit in `CRAFT_FONTS_REF` (top of `release.yml`) and builds with `CRAFT_FONTS_DIR` and
`CRAFT_FONTS_REQUIRED=1`, so desktop releases embed its Japanese fonts and fail rather than ship without them. The packages carry each font's licence as
`OFL-<family>.txt` (`copy_font_licences` in `packaging/env.sh`; the portable zip on Windows;
`Contents/Resources/Licenses` in the macOS app). Bump the pin deliberately, together with the one
in `ci.yml`. Rules: `../craftrules/standards/fonts.md`; build option: `docs/development.md` › Fonts.

### macOS

`packaging/macos/package.sh` builds `aarch64-apple-darwin` and `x86_64-apple-darwin` with
`MACOSX_DEPLOYMENT_TARGET=11.0`, joins them with `lipo`, and assembles `Prism.app`:

- **SDK:** AppKit draws Liquid Glass (the unsaved-changes alert, system menus and panels) only for
  apps linked with the macOS 26 SDK or later, so `release.yml` and `build.yml` run on `macos-26`
  (Xcode 26). The script reads the SDK back from the binary: an older one fails the build on
  GitHub Actions and is a warning locally. It doesn't change the minimum macOS, which stays 11.

- `Info.plist` is generated from `Info.plist.in`. The bundle id is `com.nkstudio.prism`.
  The plist sets `LSMinimumSystemVersion` 11.0, `NSHighResolutionCapable`, and document types:
  `.prism` (Owner), plus PSD/PSB and the image formats Prism reads (Alternate, so it never
  takes over Preview's defaults). The icon is `assets/app-icon/prism.icns`.
- **Signing** goes inside-out with the hardened runtime and a secure timestamp. The executable
  is signed first, then the bundle. There's no `--deep` on the final signature. The
  entitlements (`entitlements.plist`) are deliberately empty.
- **Notarization:** the app is zipped and sent with `xcrun notarytool submit --wait`, then the
  ticket is stapled to the app. The app goes on a DMG (`hdiutil`, with an `Applications` link
  to drag onto). The DMG is signed, notarized and stapled too. The script checks the results
  with `codesign --verify --strict`, `stapler validate` and `spctl -a -vvv`.
  Its Finder window (background, icon size and positions) comes from
  [`packaging/macos/dmg/`](../packaging/macos/dmg/README.md), the mounted disk shows the app
  icon, and its volume is named `Prism`
  without the version, which the window's background needs; the DMG file name keeps the version.
- **CLI:** the universal `prism-cli` is signed with the same Developer ID, the hardened
  runtime and a secure timestamp (identifier `com.nkstudio.prism-cli`), zipped, and the zip
  is sent to `notarytool`. Only `.app`, `.dmg` and `.pkg` can hold a stapled ticket, not a bare
  Mach-O, so Gatekeeper looks the CLI's ticket up online the first time a downloaded
  (quarantined) copy runs. Offline, that first run can be refused until the Mac is online again.
- **Verification:** `packaging/macos/verify.sh` checks the artifacts as users download them. It
  unpacks the CLI zip and requires, for the binary inside, `codesign --verify --strict`, both
  architectures, the hardened runtime flag, a `Developer ID Application` authority from
  `APPLE_TEAM_ID`, a timestamp, and `spctl --assess --type install` reporting
  `source=Notarized Developer ID` (the same online lookup Gatekeeper does). For the DMG it runs
  `codesign --verify`, `stapler validate` and `spctl --type open`. The release workflow runs it
  as its own step after packaging. With signing secrets it fails the job on any miss; without
  them it only checks signature integrity and warns, like `package.sh`. Run it locally after a
  build: `packaging/macos/verify.sh --arch aarch64`.

Locally, without certificates, the script signs ad-hoc (`codesign -s -`) and skips notarization.
That's enough to check the bundle and the DMG on your own Mac:

```sh
packaging/macos/package.sh                    # universal; needs both rustup targets
packaging/macos/package.sh --arch aarch64     # quicker, host-only
open dist/release/prism-*-macos-*.dmg
```

### Windows

`packaging/windows/package.ps1 -Arch x64|x86` builds with `-C target-feature=+crt-static`.
The static C runtime means neither the MSI nor the portable zip needs the Visual C++
redistributable, which matters for a standalone installer and costs only about 100 KB. The flag
goes in `CARGO_TARGET_<TRIPLE>_RUSTFLAGS`, so host build scripts aren't affected.

- `apps/prism/build.rs` and `apps/prism-cli/build.rs` embed the icon
  (`assets/app-icon/prism.ico`) and VERSIONINFO with the `winresource` crate
  (build dependency `0.1`). They only do this when targeting Windows. Elsewhere each
  script is a no-op, even if `PRISM_REQUIRE_WINRES` is set. Both set ProductName to Prism, CompanyName to
  NK-Studio and the original copyright line. The GUI description is
  "Prism image editor" (`prism.exe`). The CLI description is
  "Prism command-line interface", with OriginalFilename `prism-cli.exe`
  and InternalName `prism-cli`. Version strings are the Cargo package version,
  so a pre-release tag is kept; the numeric file and product versions are
  winresource's `major.minor.patch.0`. A missing resource compiler warns, so an
  optional cross-compile still links. `package.ps1` sets `PRISM_REQUIRE_WINRES=1`.
  The CLI build script then returns an error naming `rc.exe` or `windres` and does
  not panic.
- Release builds use the GUI subsystem, so Start Menu launches don't open a console window.
  The CLI stays console subsystem 3 so its output reaches the terminal.
- `prism.wxs` (WiX v5) is a per-machine install into Program Files with an advertised
  Start Menu shortcut. Prism becomes the default app for `.prism` and is listed under
  "Open with" for PSD/PSB and image files. It also registers App Paths (Win+R `prism`).
  The MSI version is the numeric `X.Y.Z`, because MSI has no pre-release field. Same-version
  upgrades are allowed so that release candidates replace each other.
- Shortcut icon identifiers keep the executable's `.exe` extension: MSI uses the identifier
  as the cached icon filename, and an extensionless filename can render as a blank document
  icon. `packaging/windows/check-icons.ps1` checks the references and extensions in CI;
  `package.ps1` also validates the built MSI with ICE50 before signing it.
- **Portable zip:** it ships `packaging/windows/portable.txt` beside `prism.exe`. That
  marker (or a `Prism.portable` file) switches on portable mode: preferences, presets,
  recovery autosaves and the GPU startup marker go to `PrismData\` next to the exe instead
  of `%APPDATA%\Prism`. If that folder isn't writable the app warns and uses `%APPDATA%`.
  The MSI has no marker. The logic is in `apps/prism/src/app_dirs.rs` and works the same
  on macOS.
- **Signing:** `packaging/windows/sign.ps1` signs both `.exe` files and then the `.msi` with
  `signtool`, using SHA-256 and an RFC 3161 timestamp. It uses whichever material is present:
  1. a `.pfx` file (`WINDOWS_CERTIFICATE`, `WINDOWS_CERTIFICATE_PASSWORD`), timestamped by
     DigiCert, or
  2. Azure Trusted Signing (`AZURE_*`): the script downloads the
     `Microsoft.Trusted.Signing.Client` dlib and timestamps with Microsoft's server.

  The script is the single place to change when the Windows signing setup changes.

Locally on Windows: `dotnet tool install -g wix --version 5.0.2`, then
`pwsh packaging/windows/package.ps1 -Arch x64`.

### FreeBSD

GitHub has no FreeBSD runners, so the `freebsd` job runs `packaging/freebsd/package.sh` in a
FreeBSD 14.3 VM (`vmactions/freebsd-vm`, pinned by commit), with the same packages as the
FreeBSD CI workflow (`.github/workflows/freebsd.yml`) plus `bash`. The script builds both
binaries with `CARGO_BUILD_JOBS=4` (more runs the 12 GB VM out of memory) and writes
`prism-<v>-freebsd-x86_64.tar.gz`. FreeBSD's `uname -m` says `amd64`; the file name uses
`x86_64` like the other artifacts. The tarball is a `/usr/local`-style tree: `bin/prism`,
`bin/prism-cli`, and under `share/` the same desktop entry, MIME type, AppStream metainfo
and hicolor icons from `packaging/freebsd`, plus the licences, `NOTICE` and `ATTRIBUTION.md` in
`share/doc/prism/`. Users install it with:

```sh
pkg install libxkbcommon wayland libX11 libXcursor libXrandr libXi libxcb mesa-libs vulkan-loader gtk3 fontconfig freetype2 alsa-lib
tar -xzf prism-<v>-freebsd-x86_64.tar.gz --strip-components 1 -C /usr/local
```

The job signs nothing, so it runs outside the `release` environment and gets no secrets. The
version, build date and commit reach the VM through the action's `envs:` (by name, never
templated into the script), and the build happens in `/var/tmp` so only `dist/` is copied back
out of the VM. The binaries aren't signed: FreeBSD has no code-signing scheme for loose
binaries, so check the tarball against `SHA256SUMS.txt`.

The FreeBSD CI workflow runs the same script after its build and test (on pushes to `main`, and
on PRs that touch `packaging/freebsd/`, `freebsd.yml` or `release.yml`), so the release job
isn't the first place it runs. Locally, on any OS, `packaging/freebsd/package.sh --dry-run` stages the tree from stub binaries
and lists the tarball, which checks the layout without a FreeBSD machine.

## In-app updates

Installed copies find new versions through a signed feed on a Cloudflare Workers static site
(`https://prism-updates.a62201631.workers.dev`; `crates/updater`,
`crates/ui-egui/src/update_ui.rs`). Help › Check for Updates… checks on demand. With
*Preferences › Integrations › Check for updates* on (the default), Prism also checks at every
launch and every four hours while it stays open. It pops up "Do you want to update now?" for a new
version unless the user chose *Skip This Version*; after *Later* it asks again at the next launch.

**What the window says.** Software Update is a small window of its own (title centred on macOS,
at the top left with a Close button on Windows) that lists what changed. The list comes from
[`packaging/release/changes.toml`](../packaging/release/changes.toml): one table per version with
a few short lines in Korean and English. `cargo xtask update publish` copies the table of the
version it publishes into the signed feed (`notes` in `latest.json`), so **write the version's
table before publishing**; without one it warns and the window shows only the Release Notes link.
Builds before 1.4.3 ignore the field.

**How it stays safe.** `stable/latest.json` lists each platform's package with its URL, size and
SHA-256. It is signed with a minisign (Ed25519) key whose public half is compiled into Prism, so a
compromised site can't make Prism install anything else. Downloads are checked against the signed
size and hash. On macOS the new `Prism.app` must also pass `codesign --verify --deep --strict` and
carry the same Team ID. The whole bundle is swapped after Prism quits (two renames, rolled back on
failure). Prism never patches files inside it, which would break the signature. On Windows the
MSI (a major upgrade) is run with `msiexec /passive` after Prism quits. Portable copies, FreeBSD
and copies that can't write their own folder get a download link instead.

**Site layout** (`NK-Studio/prism-updates`, a separate repository deployed by Cloudflare Workers
Builds on push):

```text
stable/latest.json            the feed (never cached: _headers)
stable/latest.json.minisig    its signature
wrangler.jsonc, .assetsignore, _headers   written once by the publish step
```

**Packages live on the GitHub Release**, not on the site: Cloudflare's static assets stop at
25 MiB per file and the update packages are bigger. The feed points at
`https://github.com/NK-Studio/prism/releases/download/v<version>/prism-<v>-macos-<arch>.app.zip`
(and `prism-<v>-windows-<arch>.msi`); the updater follows GitHub's redirect and still checks the
signed size and hash. The same public release carries the first-install `.dmg`
(`prism-<v>-macos-<arch>.dmg`: open it and drag Prism onto Applications), so new users and copies
that can't update in place (the feed's `download_url` is the release page) download it there.
`packaging/publish-update.sh` uploads both and, when it creates the release, takes its notes from
`packaging/release/notes.md`.

**Copies from before the move.** Prism 1.2.0 and earlier have the old Vercel feed
(`https://prism-updates.vercel.app/stable/latest.json`) compiled in, and that site no longer
exists (retired 2026-11-16). They never hear of a new version: their users install the first
release after 1.2.0 by hand, and from then on it updates through the Cloudflare feed.

To roll back, point `latest.json` at an older version whose release still has its packages
(Prism never downgrades on its own, so this only stops further updates to the bad one).
`min_supported` sends anything older to the download page.

**One-time setup:**

1. `cargo xtask update keygen --secret ~/prism-update.key` writes `packaging/update/public.key`
   (commit it) and the secret key outside the repository. Store the secret key's text as the
   `PRISM_UPDATE_SECRET_KEY` secret in the `release` environment, and keep an offline copy:
   losing it means shipping a new public key by hand.
2. Put the feed URL (`https://<site>/stable/latest.json`) in `packaging/update/feed-url.txt` and
   commit it. Builds without the key or the URL simply have updates turned off.
3. Create the site repository and connect it in the Cloudflare dashboard: Workers & Pages →
   Create → Import a repository → `NK-Studio/prism-updates`, Worker name `prism-updates` (must
   match `wrangler.jsonc`), no build command, deploy command `npx wrangler deploy`, production
   branch `main`. Set `vars.UPDATE_SITE_REPO` and `secrets.UPDATE_SITE_TOKEN` (a token that can
   push to it) in the `release` environment.

**Each release:** after publishing the GitHub Release with the update packages attached, run
*Actions → Publish update* with the version. It signs the feed for the release's packages and
pushes; Cloudflare deploys. Locally the same step is:

```sh
cargo xtask update publish --site ../prism-updates --secret ~/prism-update.key
```

**Without GitHub Actions** (local builds): `packaging/publish-update.sh` does the same from this
machine. It clones `../prism-updates`, signs the feed for `dist/release` with
`~/prism-update.key`, uploads the update packages to the GitHub Release `v<version>` (creating it
from the pushed tag) and checks they download, force-pushes a single commit (as the `NK-Studio`
gh account) and waits for the live feed. Add `--dry-run` to only print the feed (nothing is
uploaded or pushed). RustRover has *Prism Publish Update* and *Prism Publish Update (dry run)*
for it. **The packages themselves always come from GitHub Actions, never from a local build:**
the release belt (`cargo xtask release`) takes both from the `Build` workflow's run for the
version commit, `prism-macos-aarch64` (Developer ID signed, notarized, with the embedded fonts)
and `prism-windows-x64`
(`gh run download <run id> --repo NK-Studio/prism --name prism-macos-aarch64 --dir dist/release`,
then the same with `prism-windows-x64`). A package built on this Mac is ad-hoc signed: Gatekeeper
blocks its DMG, and copies installed from a signed build refuse it as an update (the Team ID
differs). The belt's macOS step checks the DMG is notarized.

**Release checklist:** `cargo xtask release start X.Y.Z` walks a release step by step: version,
commit, macOS build, smoke test, Windows build, tag, installers, feed, update check. The steps
and their checks live in `packaging/release/pipeline.json`, and progress in
`log/release/state.json`. `cargo xtask release status` shows the current step, and
`cargo xtask release done` checks it and moves on. `skip` passes an optional step, `back`
reopens the previous one. The `release` Claude skill (`.claude/skills/release/`) drives the same
commands from a conversation ("what's next?" / "done").

**Testing locally:** build a package with a throwaway key and a local feed, serve it, and run
Help › Check for Updates… from the installed copy:

```sh
cargo xtask update keygen --secret /tmp/test.key --public /tmp/test.pub
PRISM_UPDATE_URL=http://127.0.0.1:8765/stable/latest.json PRISM_UPDATE_PUBKEY="$(tail -1 /tmp/test.pub)" \
  DIST=/tmp/prism-dist packaging/macos/package.sh --arch aarch64
cargo xtask update publish --site /tmp/site --base-url http://127.0.0.1:8765 --dist /tmp/prism-dist --version 9.9.9 --secret /tmp/test.key --public /tmp/test.pub
python3 -m http.server 8765 --directory /tmp/site
```

The publish step looks for `prism-9.9.9-*` files, so first copy the package under that name.
`--public` names the test key's public half: publish refuses a secret key that doesn't match it
(by default `packaging/update/public.key`, the key compiled into Prism).
Debug builds also accept `PRISM_UPDATE_PUBKEY` at run time. `PRISM_UPDATE_URL` overrides the
feed URL at run time in any build, which is harmless because the signature is still checked.

## Secrets

Secrets live in two repository environments (*Settings → Environments*):

- **`macos-signing`**, deployment branch `main`: the `APPLE_*` and
  `KEYCHAIN_PASSWORD` secrets below, and nothing else. The macOS jobs of `release.yml` and of
  `build.yml` (signed Apple Silicon builds of every `main` push) declare it.
- **`release`**, deployment branch `release` only: retired with the branch and no longer
  exists; it only matters if `release.yml` is revived (Windows signing secrets would go there).

The update feed's two secrets are **repository secrets** (*Settings → Secrets and variables →
Actions*), read by the `GitHub Release` job of `build.yml`:

| Secret | What it is | Used for |
|---|---|---|
| `PRISM_UPDATE_SECRET_KEY` | the minisign secret key, the contents of `~/prism-update.key` on the maintainer's Mac (made once by `cargo xtask update keygen`) | signs `stable/latest.json`; installed copies check that signature against `packaging/update/public.key` compiled into them and refuse anything else |
| `UPDATE_SITE_TOKEN` | a fine-grained token with Contents read/write on NK-Studio/prism-updates only | pushes the signed feed to the site repository, which Cloudflare deploys (`GITHUB_TOKEN` can only write to this repository) |

The feed key is **not** the Apple signing key: `APPLE_CERTIFICATE` signs the app and DMG for
macOS, the minisign key signs the feed for Prism's updater, and neither can stand in for the
other. Keep the same minisign key for good: with a new one, installed copies reject every feed.
Set them once from the Mac that holds the key:

```sh
gh secret set PRISM_UPDATE_SECRET_KEY -R NK-Studio/prism < ~/prism-update.key
gh secret set UPDATE_SITE_TOKEN -R NK-Studio/prism      # paste the token
gh workflow run build.yml -R NK-Studio/prism --ref main  # publishes the feed if it lags
```

Without them the GitHub Release still goes out and the job warns "Update feed not published";
`packaging/publish-update.sh` from the Mac is the manual fallback. The belt's `secrets` step
checks both are set.

**Status (2026-12-14):** the original feed key (key ID `5974E328C430D8F7`, compiled into 1.6.2
and earlier) was lost, so a new pair was made (key ID `AD08A8D54786A3BB`, secret half in
`~/prism-update.key` on the maintainer's Mac). Copies up to 1.6.2 check the old key and reject
every feed signed with the new one; their automatic check stays quiet about it. Those users
install the first release built with the new key (1.6.3 or later) once by hand, from GitHub
Releases; it updates itself from then on. Still to do: set both feed secrets, then release a
version with the new `public.key`, which `Build` publishes to the feed.

Each secret is optional. If one is missing, that platform's artifacts are unsigned and
the run shows a `::warning::`.

| Secret | Used for |
|---|---|
| `APPLE_CERTIFICATE` | base64 `.p12` with "Developer ID Application: <your company> (<team id>)" |
| `APPLE_CERTIFICATE_PASSWORD` | password for that `.p12` |
| `KEYCHAIN_PASSWORD` | password for the temporary CI keychain (random if unset) |
| `APPLE_API_KEY` | App Store Connect API key (`AuthKey_<key id>.p8` contents) used by `notarytool`; preferred over `APPLE_ID` |
| `APPLE_API_KEY_ID` | that key's ID |
| `APPLE_API_ISSUER` | issuer ID (App Store Connect → Users and Access → Integrations) |
| `APPLE_ID` | Apple ID used by `notarytool` when no API key is set |
| `APPLE_PASSWORD` | app-specific password for that Apple ID |
| `APPLE_TEAM_ID` | `9PA2HRW995`, the team ID in the certificate's name; `verify.sh` checks the signature against it |
| `WINDOWS_CERTIFICATE` | base64 `.pfx` code-signing certificate |
| `WINDOWS_CERTIFICATE_PASSWORD` | password for that `.pfx` |
| `AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET` | service principal for Azure Trusted Signing (an alternative to the `.pfx`) |
| `AZURE_SIGNING_ENDPOINT` | e.g. `https://eus.codesigning.azure.net` |
| `AZURE_SIGNING_ACCOUNT`, `AZURE_CERT_PROFILE` | Trusted Signing account and certificate profile names |

`GITHUB_TOKEN` creates the release. Only the final job gets `contents: write`.

On macOS, `packaging/macos/import-cert.sh` decodes the `.p12` into a temporary keychain
(`security create-keychain`, then `security import`, then `set-key-partition-list` so codesign
can use the key without a prompt). It exports the identity's SHA-1 as `MACOS_SIGN_IDENTITY`.
The keychain is deleted at the end of the job.

## Icons

`assets/app-icon/prism.svg` is the canonical icon: the owner's ArtCraft drawing of a
nine-tailed kitsune, vectorised (MIT OR Apache-2.0, see `LICENSE.txt` there; palette and
geometry in `README.md`). `packaging/icons.sh` regenerates the 1024 px PNG, the `.icns`, the `.ico` (packed by
`cargo xtask ico`) and the hicolor PNGs from it. It needs `resvg`, plus `iconutil` on macOS.
The outputs are committed, so packaging never needs those tools.

## Checks

`.github/workflows/packaging-lint.yml` runs in seconds on any change to `packaging/`, the
workflows or the icons. It runs actionlint, shellcheck, a PowerShell parse, xmllint,
`desktop-file-validate` and `appstreamcli validate` for FreeBSD metadata.

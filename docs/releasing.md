# Releasing Luna for Windows

Luna's update button is not Windows Update and is not a self-updater.
[`updates.rs`](../src-tauri/src/updates.rs) checks the public GitHub Releases API
about one minute after launch, then once a day. It compares the latest published
release's version tag against the running binary's Cargo version. **Settings → Version
→ Get version …** opens the release page; the user downloads and runs the installer.
A push to `main` or a draft release alone doesn't make the button appear.

## Updates and releases

Record shipped changes in the changelog. Documentation and CI changes do not need
an installer. Publishing is separate from merging; keep previous releases available.

## Prepare and verify

1. Follow the [contribution checks](../AGENTS.md#contributing-changes). Prepare the
   version bump in a pull request and build from the intended merged commit in a clean
   worktree. Never ship a preview executable or a build from a dirty tree.
2. Bump the version in [`src-tauri/Cargo.toml`](../src-tauri/Cargo.toml) and
   [`src-tauri/tauri.conf.json`](../src-tauri/tauri.conf.json), and update the root Luna
   package version in [`src-tauri/Cargo.lock`](../src-tauri/Cargo.lock). Use that
   version in the Git tag (for example, `v0.1.1`). Optional widget packages are
   versioned and distributed separately. Do not put them in the app ZIP. The Rust
   startup test checks that Luna neither installs widgets nor changes existing widget files.
3. Run the Rust tests (`cargo test --locked` from `src-tauri`) and the full
   [browser suite](../tests/ui/README.md) on the release commit. Passing PR checks
   don't replace release-package checks. Use Windows desktop verification for the
   behavior affected by the release. Check fresh and upgraded profiles (including
   previously hidden Chat). For first-open changes, compare the public build and preview
   with separate fresh Luna and WebView2 profiles on isolated Windows. Open Chat as soon
   as the cat appears, then close and reopen it. Record the click-to-visible delay and
   the entrance duration and smoothness separately. The `slow opening` entries in
   `luna.log` only cover the delay before the entrance. On mixed-scale monitors, also
   check that the initial WebView zoom and viewport settle while hidden, and that browsing
   or moving Luna across monitors preserves the panel's size and position. For changes
   to the shared WebView2 flags, verify the release binary with no browser-argument
   override. Check transparency and an embedded site as well as Chat and Settings. Testing
   only a new extraction folder does not reset either profile. Also check removing all
   optional bubbles, missing-kind recovery, native reply hover near a
   screen edge, and ordinary app shortcut launching. With a disposable widget, check
   that a browser download appears in **Add a bubble** (including with Downloads moved),
   **Add** recycles matching packages, **Update** preserves saved content, and gallery
   **Delete widget** recycles the installed folder without removing saved files. Verify
   the separate To-do download is available before publishing a Luna release that no
   longer bundles it. Retest standalone To-do with `LUNA_TEST_KINDS` if releasing it
   alongside the app. Build the Windows x64 executable using the
   [README's build instructions](../README.md#building). On a memory-constrained
   machine, `-j 1` runs one build job at a time; keep temporary build output on a
   drive with room. Use separate checkouts for the browser tests and the Windows build:
   browser tests briefly write fixture pages into `ui/`, which the build also reads.
4. Create a zip with these files at its root:
   - `Luna.exe` and `WebView2Loader.dll` from the same build output
   - `Install-Luna.ps1`, `Uninstall-Luna.ps1`, and `README.txt` from
     [`packaging/`](../packaging)
   - `Manrope-OFL.txt` and `Silkscreen-OFL.txt` from [`ui/fonts/`](../ui/fonts)
5. Extract the final zip into a fresh folder and verify its contents, the Windows
   executable's version, and the archive's SHA-256. Check the packaged PowerShell
   scripts for syntax errors. A manual installer run is not required for every release:
   - If the installer, install destinations, or sign-in integration changed, run the
     actual ZIP on isolated Windows, manually or through automation. Check fresh install
     and in-place upgrade from the previous public release, including the destination,
     executable version, Start menu shortcut, data retention, and sign-in target.
   - Otherwise, if an installer run is unavailable, compare the packaged install and
     uninstall scripts against the previous public ZIP and verify the destination and
     sign-in integration code is unchanged. Use automated regression checks for any
     changed startup or data migration behavior, and record the Windows runtime checks
     already performed. If the evidence is incomplete, keep the release in draft.
     If this route passes, disclose that the actual ZIP installer was not run.

   The [installer test script](../tests/installer/Test-Installer.ps1) uses stand-in
   binaries and temporarily stops Luna and changes shortcuts and startup settings.
   Keep that script in an isolated environment. A build, archive check, browser test,
   or direct launch of the unpacked executable is not an installer run.

## Draft, publish, and confirm

1. Create a GitHub **draft** with the user-facing release notes and the Windows zip.
   Verify the uploaded asset's checksum matches the local archive.
2. Before publishing, make sure the remote version tag points at the exact commit
   used to build the archive, including the version bump. Publish as a regular
   release and verify GitHub's `releases/latest` endpoint returns the expected tag.
3. Check the update path from an older Luna: let it run for a minute. For builds with a
   clickable announcement, verify that clicking it opens **Settings** at **Version**.
   If the older build supports deferred announcements, keep Chat open through the
   first check, then close it and verify that the notice appears once Luna is idle.
   Open Version manually if the older build doesn't support a clickable announcement
   or has already announced the release. Confirm that **Get version …** opens the
   published release.
   The installed version only changes after the installer runs.

## Replacing an everyday copy

The installer chooses a folder from the sign-in task, Start menu shortcut, or running
copy unless you specify `-InstallDir`. If a test build has been launched, that guess
can point to the test folder. Back up the installed files, finish any active
conversations, quit Luna, and pass the intended install folder explicitly when
there are multiple copies. Verify the running executable's path and version and,
if sign-in startup is enabled, verify its task points to the same executable.
Do not delete test folders while a shortcut or sign-in task still points to them.

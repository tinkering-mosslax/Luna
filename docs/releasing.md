# Releasing Luna for Windows

Luna's update button is not Windows Update and is not a self-updater.
[`updates.rs`](../src-tauri/src/updates.rs) checks the public GitHub Releases API
about one minute after launch, then once a day. It compares the latest published
release's version tag against the running binary's Cargo version. **Settings → Version
→ Get version …** opens the release page; the user downloads and runs the installer.
A push to `main` or a draft release alone doesn't make the button appear.

## Updates and releases

Every completed merge is an update. The pull request records what changed and how it
was verified. Updates that change what users install or run belong in a versioned
release and the changelog; documentation, CI, and other development-only updates do
not need a new download. Publishing is a separate step after release verification;
keep the previous release available.

## Prepare and verify

1. Follow the [development workflow](../AGENTS.md#required-one-folder-and-branch-per-update).
   Prepare the version bump on the update branch before merging, or in a dedicated
   release PR. Build from the intended merged commit in a clean worktree. Keep release
   checkouts and verification files together under `Development Files/Release vX.Y.Z/`,
   or inside the existing update folder when releasing a single update. Never ship
   a preview executable or a build from a dirty tree.
2. Bump the version in [`src-tauri/Cargo.toml`](../src-tauri/Cargo.toml) and
   [`src-tauri/tauri.conf.json`](../src-tauri/tauri.conf.json), and update the root Luna
   package version in [`src-tauri/Cargo.lock`](../src-tauri/Cargo.lock). Use that
   version in the Git tag (for example, `v0.1.1`). If a built-in bubble changed,
   also raise its own `kind.json` version; the app version alone does not replace a
   widget already installed in the user's kinds folder. For the to-do widget,
   the Rust upgrade test starts from a copy of the previous manifest and a stale
   page in a temporary folder, then checks which page is served after installation.
3. Run the Rust tests (`cargo test --locked` from `src-tauri`) and the full
   [browser suite](../tests/ui/README.md) on the release commit. Passing PR checks
   don't replace release-package or Windows desktop verification. Build the Windows x64 executable using the
   [README's build instructions](../README.md#building). On a memory-constrained
   machine, `-j 1` runs one build job at a time; keep temporary build output on a
   drive with room. Use separate checkouts for the browser tests and the Windows build:
   browser tests briefly write fixture pages into `ui/`, which the build also reads.
4. Create a zip with these files at its root:
   - `Luna.exe` and `WebView2Loader.dll` from the same build output
   - `Install-Luna.ps1`, `Uninstall-Luna.ps1`, and `README.txt` from
     [`packaging/`](../packaging)
   - `Manrope-OFL.txt` and `Silkscreen-OFL.txt` from [`ui/fonts/`](../ui/fonts)
5. Extract the zip into a fresh folder and verify its contents, the Windows
   executable's version, and the archive's SHA-256. Smoke-test the Windows app. Test
   an in-place installer update in an isolated Windows environment: confirm the
   destination, preserved settings and history, executable version, shortcut, and
   sign-in behavior. The [installer test script](../tests/installer/Test-Installer.ps1)
   uses stand-in binaries and temporarily stops Luna and changes Windows shortcuts
   and startup settings; don't run it on someone's live setup without coordinating
   that interruption. A successful build, archive check, or browser test is not an
   installer run.

## Draft, publish, and confirm

1. Create a GitHub **draft** with the user-facing release notes and the Windows zip.
   Verify the uploaded asset's checksum matches the local archive.
2. Before publishing, make sure the remote version tag points at the exact commit
   used to build the archive, including the version bump. Publish as a regular
   release and verify GitHub's `releases/latest` endpoint returns the expected tag.
3. Check the update path from an older Luna: let it run for a minute, reopen
   **Settings → Version** if needed, and confirm the button opens the published
   release. The installed version only changes after the installer runs.

## Replacing an everyday copy

The installer chooses a folder from the sign-in task, Start menu shortcut, or running
copy unless you specify `-InstallDir`. If a test build has been launched, that guess
can point to the test folder. Back up the installed files, finish any active
conversations, quit Luna, and pass the intended install folder explicitly when
there are multiple copies. Verify the running executable's path and version and,
if sign-in startup is enabled, verify its task points to the same executable.
Do not delete test folders while a shortcut or sign-in task still points to them.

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
   screen edge, and ordinary app shortcut launching. Check the native dotted **+** beside
   Luna opens **New Widget**, including when clicking between the plus glyph and dotted
   rim. Right-clicking a widget should show only its compact context menu. Check Esc
   and outside-click dismissal without moving the row or hiding an underlying Chat.
   Time cold and warm right-button release to the first visible popup frame; do not
   use WebView construction time as paint latency. From a focused app, click Luna's
   Chat bubble and immediately type harmless text without clicking inside the window.
   Repeat after tucking Chat away and compare with clicking a Reply. Send by Enter and
   by button; the new message should rise gently once, with no send motion under
   Reduced Motion. Right-click a widget and press the arrow keys and Esc without clicking
   into its popup; open **Review request** and use Tab/Enter the same way. Hover the
   **Due** pill from different sides (same path as Reply), and keep the pointer on a
   new-version notice past eight seconds (it stays until you leave it). Leave the popup open across multiple
   sprite topmost refreshes; the sprite must never cover an action. Choose **Widget settings** to check
   the separate panel. Compare its entrance with clicking the same widget bubble. After
   Music learns its height on the first open, check it doesn't stretch when reopened.
   On a mouse opening, Back should have no ring; Tab should show keyboard focus. Close
   Settings and right-click a different bubble immediately to check the next popup.
   Hover and leave a long native reply teaser, also near an edge:
   words should reveal while the glass grows, with no blank expanded frame or lost click.
   Approach the same pill from above, below, left and right: the preview should
   take the same path and stay open over every edge. Hover a rounded corner while
   keeping the pointer still, then leave and come back partway through the change.
   Check that the balloon never snaps or flashes. Hover a fresh teaser for at least
   six seconds, then leave toward Luna and away from her on separate runs: the
   teaser should close before **Reply** hands off to the generic unread hint or
   another queued reply. Re-enter mid-collapse, and repeat with Reduced Motion.
   Compare a short teaser, a multiline teaser and the click into Chat: the one-line
   hover should widen without thickening, and finish sooner than a taller preview.
   In an exclusive fullscreen test, check that Luna packs up and hops onto the free
   monitor without a slow glide or abrupt landing, stealing game focus, or stopping
   an active reply. Test monitors to the left/right and stacked if available. Alt-Tab and quit
   the game; she should stay on the new monitor. Repeat with Reduced Motion, with
   Borderless, with Luna already on another screen, and with a single monitor (no
   invisible click target; return to the same spot).
   Run three chats at once (Main Chat, a New Widget draft, one widget's Customize) and let
   them finish out of order while typing in another. Each Reply notice should name its place
   and open that exact chat on its own page with the draft kept. Verify that none of the
   three chats appear in another surface's Open Chats or set another surface's header dot.
   Let a widget teaser expire: desktop Reply should still find it. Archive the widget:
   its reply should stop contributing to the desktop count until restored. Read all
   remaining replies, click outside, and check that no Reply pill comes back.
   In the widget page, check the Settings dot and its Chats count while a reply is
   unread. Neither should show a different widget's reply. In the native launcher,
   look for a top-right reply dot on the owning bubble and an independent top-left
   To-do count; read the reply and check that only the dot clears. Try Matchday's
   New Chat on first open and repeated opens, including a double click during loading.
   Open Chats from Widget Settings: the old page should stay steady until the
   saved rows are ready, then crossfade once. Back must return directly to the
   same Settings page, without a blank frame, flicker or slide. Also open Widget
   Settings from a widget and go back, and try New Widget's Chats, naming and
   Widget Library pages. In a widget conversation, open the picker
   from the header instead; Back should return to that conversation. Repeat on a
   content-sized widget and a manually sized widget, with and without Reduced Motion.
   Close Customize and reopen Main Chat's picker: no saved-widget history should remain. Choose the current or
   a different Open Chats row and type without clicking. In widget history, confirm a
   disposable chat's deletion: the list closes the gap without a jump and retains
   keyboard focus. Repeat with Reduced Motion. Delete a draft: its chat leaves the lists.
   Close Chat, Settings, and New Widget from both sides of Luna: the panel should never
   expand to a different size on exit, and the row should open only after the panel closes. From
   another app or a non-Chat panel, use **Ctrl+Alt+L** twice at different pointer positions:
   Luna should visibly crouch and leap, then settle beside the pointer without opening
   or focusing any panel. Record a different summon chord in Settings, confirm the old
   chord no longer calls her, and reset it. Enable **Draw a circle to summon** and draw
   one quick circle in either direction with no buttons held. Check that the leap starts
   near loop closure without needing a second turn and accepts another loop after landing.
   Check that ordinary pointing, dragging, small fidgets and angular strokes do not
   summon, and that the same deliberate circle does nothing with the setting off. Measure time to typing after
   explicitly choosing Chat, warm and after idle. Inspect the transparent edges of Chat, Settings, New Widget and
   Review for an OS outline at different display scales. Check the **Agent** controls and
   **Customize** under each widget's settings, not in Chat. Verify Settings matches
   the widget's dimensions before and after resizing. Verify that a direct Music
   option can still be changed in Widget Settings. In a disposable Windows profile,
   install an unshared fixture package with a simple label and a synthetic saved file.
   Use Pi, then Claude Code, to propose a small change. Preview
   it and confirm it hasn't changed live code, contacted a site, or read the saved
   file. Check **Keep Original**, then retry and **Keep Changes**, verifying the
   saved record and preferences are unchanged. With an approved fixture permission,
   confirm it is committed with that code revision only. Check stale review, Stop
   (discard the result), and refusal of an unsupported connection without invoking
   its Chat process. Run the interrupted Keep tests before and after commit and
   with the settings file locked on Windows. Do not ship the editor on fixture
   evidence alone: an authenticated turn and native WebView2 review/Keep in a
   disposable profile are still required.
   Right-click the same Chat agent twice, then switch rapidly between different agents;
   the menu must not close and reopen. In an already open Pi
   chat, reopen `/model` and compare its choices with Pi's catalog. Verify that the
   left-aligned Model and right Context bar reflect Pi state and session stats. Check
   model and usage updates during a supported ACP session and a Claude reply. Resize
   a widget's Customize chat and confirm its main view and Settings share the new size.
   Close and reopen an unfinished New Widget page, then verify completing an add resets
   it to choices. Visit an unrelated widget and verify the sizes remain independent.
   With a disposable Windows profile, check **Install widget file…** (including with Downloads
   moved), matching package recycling on **Add**, **Update** preserving saved content,
   and widget **Delete…** recycling the installed folder without removing saved files. A
   failed settings save must leave the package untouched. With Luna low on
   the screen, and in turn a chat working, an unread reply, **Due** and **Review request** from another chat: open and close Chat, a
   widget and Settings, and click each of them. The clicked one should go at
   once, and each should come back over her head only after the panel is gone. All of them
   should be on her free side as soon as a widget, its settings or Settings opens, sinking
   into her and growing out there in one smooth move, go the same way as it closes, and never show for the chat on screen. Open those from the row
   and from its right-click menu, with the pointer on Luna and off her: the row and the pill
   should never overlap. Verify
   the separate To-do download is available before publishing a Luna release that no
   longer bundles it. Retest standalone To-do with `LUNA_TEST_KINDS` if releasing it
   alongside the app. Build the Windows x64 executable using the
   [README's build instructions](../README.md#building). On a memory-constrained
   machine, `-j 1` runs one build job at a time; keep temporary build output on a
   drive with room. Use separate checkouts for the browser tests and the Windows build:
   browser tests briefly write fixture pages into `ui/`, which the build also reads.
   Before building, put [Luna's registrations](../src-tauri/registration/README.md) in the
   worktree. Then check that **Settings → Accounts** offers Google and Microsoft.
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

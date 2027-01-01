# Local Windows builds in Luna

This feature is for people developing Luna. It is off by default. It does not install Rust, WSL, or test dependencies, and does not turn on Google features.

1. In Main Chat, select the Luna workspace, its `source` checkout, or a registered Luna update worktree.
2. Open the project picker and turn on **Automatic builds**. The checkbox saves the choice directly, without a pop-up. Only turn it on for a workspace whose code you trust.
3. Leave Luna running. Chat can be closed. An eligible idle workspace chat, or a chat for the exact update, receives the result without Luna switching chats or opening Chat.

Luna recognizes the existing `source/.git/worktrees` registrations in the approved workspace. Only linked worktrees at `Development Files/<Update>/worktree` with matching Git metadata are eligible; the main checkout, redirected folders, and unrelated projects are not. One approval covers future registered updates in that workspace. Turning it off prevents future builds, not a build that already started.

The first scan establishes a baseline. Luna waits for new code to settle and for active chats to finish. A full-screen app or game doesn't block the build; the build can still use CPU and disk while you play. For an already-edited update, select its exact worktree and send **Build and test this update**. One local build can run at a time. Luna retries its interrupted automatic build on restart if the approval and worktree are still in place.

If an automatic build's process fails and Windows reports less than 512 MiB free on the update's output drive or the registered Ubuntu disk's host drive, Luna waits until each low drive has at least 12 GiB free, then retries **once**. The retry still needs an eligible idle chat and the saved approval. These thresholds aren't a guarantee that a build fits. Clearing space inside Ubuntu alone may not recover space on its Windows host drive.

Luna also checks the **latest** build record of each registered worktree when it starts. That can restore a recorded low-space retry, or pick up a failure from an older Luna version if the last build is no more than seven days old and its log has specific disk-full or WSL disk-error evidence. In this case both Windows drives must have at least 12 GiB free. It checks and builds the **current** worktree, never the old reviewed source. A newer attempt supersedes the old record, and turning Automatic builds off cancels pending retries. For an ordinary build failure or a failed retry, use **Build and test this update** to retry unchanged code manually.

Luna pauses tracked agent launches before running its fixed build recipe on a checked source copy. WSL compiles a temporary copy from a neutral path so the Windows app does not include the workspace's local folder path. Luna removes that copy when the build ends; the reviewed snapshot stays with the logs. Each update's copy always uses the same path, so libraries compiled for one build are reused by the next and only Luna herself is compiled again. An update's first build, and the first after the build recipe or the dependencies change, compiles everything. It uses the existing `Ubuntu-24.04` WSL environment, offline locked Cargo, Windows Clippy, Rust tests, and a Windows release build. Where present, the native Windows test helper runs too. Browser tests are separate. Output, checksums, the reviewed file list, and the log stay in the update's `verification/chat-build-*/` folder. **Show in folder** opens the latest saved preview's folder; it doesn't switch or install Luna. You can still open that folder after turning automatic builds off. No previews are installed, tagged, or published.

Your approval covers one exact recipe. When a new Luna version changes it, **Automatic builds** is off until you turn it on again.

**Registration files:** Do not place real OAuth registration inputs in a worktree
built this way; Git ignore rules do not exclude them from its saved source snapshot.
For an isolated Google test, follow the [preview launch instructions](../src-tauri/registration/README.md#isolated-google-preview) instead.

**Trust boundary:** This authorizes project code to run with your usual local WSL development permissions. Cargo's offline flag does not sandbox build scripts or tests. An agent does not receive a new shell command, a WSL grant, or a way to choose an arbitrary build path. This gate counts only tracked Luna agents, not other independently launched programs.

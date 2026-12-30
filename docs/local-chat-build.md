# Local Windows builds in Luna

This feature is for people developing Luna. It is off by default. It does not install Rust, WSL, or test dependencies, and does not turn on Google features.

1. In Main Chat, select the Luna workspace, its `source` checkout, or a registered Luna update worktree.
2. Open the project picker and turn on **Automatic builds**. The checkbox saves the choice directly, without a pop-up. Only turn it on for a workspace whose code you trust.
3. Leave Luna running. Chat can be closed. An eligible idle workspace chat, or a chat for the exact update, receives the result without Luna switching chats or opening Chat.

Luna recognizes the existing `source/.git/worktrees` registrations in the approved workspace. Only linked worktrees at `Development Files/<Update>/worktree` with matching Git metadata are eligible; the main checkout, redirected folders, and unrelated projects are not. One approval covers future registered updates in that workspace. Turning it off prevents future builds, not a build that already started.

The first scan establishes a baseline. Luna waits for a new code change to settle, and for active chats and full-screen apps to finish. For an already-edited update, select its exact worktree and send **Build and test this update**. One local build can run at a time. Luna retries its interrupted automatic build on restart if the approval and worktree are still in place.

Luna pauses tracked agent launches before running its fixed build recipe on a checked source copy. WSL compiles a temporary copy from a neutral path so the Windows app does not include the workspace's local folder path. Luna removes that copy when the build ends; the reviewed snapshot stays with the logs. It uses the existing `Ubuntu-24.04` WSL environment, offline locked Cargo, Windows Clippy, Rust tests, and a Windows release build. Where present, the native Windows test helper runs too. Browser tests are separate. Output, checksums, the reviewed file list, and the log stay in the update's `verification/chat-build-*/` folder. **Show in folder** opens the latest saved preview's folder; it doesn't switch or install Luna. You can still open that folder after turning automatic builds off. No previews are installed, tagged, or published.

**Trust boundary:** This authorizes project code to run with your usual local WSL development permissions. Cargo's offline flag does not sandbox build scripts or tests. An agent does not receive a new shell command, a WSL grant, or a way to choose an arbitrary build path. This gate counts only tracked Luna agents, not other independently launched programs.

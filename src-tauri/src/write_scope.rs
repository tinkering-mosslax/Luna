//! What an agent Luna starts may change on disk, whichever agent or model it is.
//!
//! Every agent program goes through [`command`]: Luna starts herself as a small helper
//! (`--luna-scope ...`), which gives the agent a Windows *write-restricted* token. It reads and
//! writes as you do, except where a SID of its own is refused: Luna's settings, installed
//! widgets, Customize drafts, and widget packages in your projects. Everything the agent
//! starts inherits that. (Customize runs no tools at all: see widget_edit.rs.)
//!
//! The helper holds the protected folders open while the agent runs (so they can't be moved
//! aside and replaced), and a job ends everything the agent started when the helper ends.
//! If any step fails, nothing is started: there is no unrestricted fallback.
//!
//! This stops an agent's own file changes, by any path. It isn't a defence against a hostile
//! program asking another one (Task Scheduler, say) to act for it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const FLAG: &str = "--luna-scope";
const INNER: &str = "--luna-scoped";
/// The helper's exit code when it couldn't set the limits.
pub const REFUSED: i32 = 125;

// Ordinary WSL launcher programs are not available from a tracked agent job.
// This is not a general boundary around every virtualization API.
#[cfg(all(windows, feature = "local-build"))]
fn opens_wsl(program: &str) -> bool {
    let path = program.to_lowercase().replace('/', "\\");
    let (dir, name) = path.rsplit_once('\\').unwrap_or(("", &path));
    let distro = ["ubuntu", "debian", "kali"].iter().any(|d| name.starts_with(d)) && dir.contains("\\windowsapps");
    matches!(name, "wsl.exe" | "wslg.exe" | "wslconfig.exe") || distro
        || (name == "bash.exe" && (dir.ends_with("\\system32") || dir.ends_with("\\sysnative")))
}

#[cfg(all(windows, feature = "local-build"))]
pub(crate) const LAUNCH_PAUSED: &str = "Luna is reviewing or building an update. Chat replies resume when it finishes.";

#[cfg(all(windows, feature = "local-build"))]
pub(crate) fn guard_build_host() -> Result<(), String> {
    static GUARDED: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    GUARDED.get_or_init(platform::guard).clone()
}

#[cfg(all(windows, feature = "local-build"))]
pub(crate) fn with_quiet_build<T>(stop: impl FnOnce() -> Result<(), String>, action: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    guard_build_host()?;
    platform::with_quiet_build(stop, action)
}

/// Something only you may see is on screen, or about to be.
static PRIVATE_VIEW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// (chat.js puts your message back in the box when it gets this)
#[cfg(all(windows, feature = "local-build"))]
pub(crate) fn check_private_view() -> Result<(), String> {
    if PRIVATE_VIEW.load(std::sync::atomic::Ordering::SeqCst) { return Err("A widget is showing private things, so Luna's agents are paused. Close it and try again.".into()); }
    Ok(())
}
pub(crate) fn private_view_open() -> bool { PRIVATE_VIEW.load(std::sync::atomic::Ordering::SeqCst) }
/// Opening and closing it take turns.
static PRIVATE_TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// End Luna's agents (`rest` asks her chats to) and let none start until `close_private_view`:
/// an agent could read the screen. An error means nothing private may be shown.
pub(crate) fn open_private_view(rest: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    #[cfg(all(windows, feature = "local-build"))]
    {
        use std::sync::atomic::Ordering::SeqCst;
        guard_build_host()?;
        let _turn = PRIVATE_TURN.lock().unwrap_or_else(|e| e.into_inner());
        if PRIVATE_VIEW.swap(true, SeqCst) { return Ok(()); }
        let quiet = platform::seal_agents(rest);
        if quiet.is_err() { PRIVATE_VIEW.store(false, SeqCst); }
        quiet
    }
    #[cfg(not(all(windows, feature = "local-build")))]
    {
        let _ = rest;
        Err("This Luna can't pause her agents, so she can't show private things.".into())
    }
}

/// Call once nothing private is on screen any more.
pub(crate) fn close_private_view() -> Result<(), String> {
    use std::sync::atomic::Ordering::SeqCst;
    let _turn = PRIVATE_TURN.lock().unwrap_or_else(|e| e.into_inner());
    if !PRIVATE_VIEW.load(SeqCst) { return Ok(()); }
    #[cfg(all(windows, feature = "local-build"))]
    platform::release_agents()?;
    PRIVATE_VIEW.store(false, SeqCst);
    Ok(())
}

#[cfg(all(windows, feature = "local-build"))]
pub(crate) fn check_agent_launch() -> Result<(), String> {
    if crate::luna_build::active() { return Err(LAUNCH_PAUSED.into()); }
    check_private_view()?;
    platform::check_agent_launch()
}

#[cfg(all(windows, feature = "local-build"))]
pub(crate) const NO_AGENTS_FILE: &str = "D:P(A;;FA;;;SY)(A;;FA;;;S-1-2-0)(A;;RC;;;OW)";

#[cfg(all(windows, feature = "local-build"))]
pub(crate) fn new_private_build_grant(path: &Path) -> std::io::Result<std::fs::File> {
    platform::new_private_build_grant(path)
}

/// Are agents kept out of this process? Ask before holding or reading a secret.
pub(crate) fn guarded() -> bool {
    #[cfg(all(windows, feature = "local-build"))]
    return guard_build_host().is_ok();
    #[cfg(not(all(windows, feature = "local-build")))]
    false
}
#[cfg(all(windows, test, feature = "local-build"))]
pub(crate) use platform::as_agent;

/// The command that starts `program` for an agent, unable to change widget code or Luna's
/// settings. `projects`: folders it works with, whose widget packages are protected too.
pub fn command(program: &Path, projects: &[&str]) -> Command {
    if cfg!(any(not(windows), test)) {
        return Command::new(program);
    }
    let own = std::env::current_exe().unwrap_or_default(); // (missing: it won't start)
    let mut cmd = Command::new(own);
    cmd.args(helper_args(&protected(projects), program));
    cmd.env_remove("LUNA_TEST_GOOGLE_REGISTRATION");
    #[cfg(all(windows, feature = "local-build"))]
    platform::attach_build_gate(&mut cmd);
    cmd
}

fn helper_args(deny: &[PathBuf], program: &Path) -> Vec<OsString> {
    let mut a: Vec<OsString> = vec![FLAG.into()];
    a.extend(deny.iter().map(Into::into));
    a.push("--".into());
    a.push(program.into());
    a
}

fn parse(args: impl Iterator<Item = OsString>) -> Option<(Vec<PathBuf>, Vec<OsString>)> {
    let mut args = args.peekable();
    let mut deny = vec![];
    while args.peek()? != "--" {
        deny.push(PathBuf::from(args.next()?));
    }
    args.next();
    let program: Vec<OsString> = args.collect();
    (!deny.is_empty() && !program.is_empty()).then_some((deny, program))
}

/// Luna's own folders, then the widget packages in `projects`.
fn protected(projects: &[&str]) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = vec![];
    for dir in [crate::config::config_dir().unwrap_or_default(), crate::kinds::dir(), crate::widget_workspace::root()] {
        let _ = std::fs::create_dir_all(&dir);
        if !all.iter().any(|a| dir.starts_with(a)) {
            all.push(dir);
        }
    }
    let mut found = vec![];
    for p in projects.iter().filter(|p| !p.is_empty()) {
        packages(Path::new(p), &mut found);
    }
    found.sort();
    found.dedup();
    // (by where they really are: Luna's own folder may be a link into a project. An installed
    // widget held here by its other path couldn't be updated while any agent ran.)
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let own: Vec<_> = all.iter().map(|a| real(a)).collect();
    found.retain(|f| { let f = real(f); !own.iter().any(|a| f.starts_with(a)) });
    if found.len() > MAX_PACKAGES {
        crate::util::log(&format!("Only the first {MAX_PACKAGES} of {} widget packages in your projects are protected.", found.len()));
        found.truncate(MAX_PACKAGES);
    }
    all.extend(found);
    all
}

const MAX_PACKAGES: usize = 60;
const MAX_LOOKED_AT: usize = 4000;

/// Widget packages (a `kind.json` beside a `view.html`) near the top of a project.
fn packages(project: &Path, found: &mut Vec<PathBuf>) {
    let mut next = std::collections::VecDeque::from([(project.to_path_buf(), 0)]);
    let mut looked = 0;
    while let Some((dir, depth)) = next.pop_front() {
        looked += 1;
        if looked > MAX_LOOKED_AT { return; }
        if dir.join("kind.json").is_file() && dir.join("view.html").is_file() {
            found.push(dir);
            continue;
        }
        if depth == 4 { continue; }
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = e.file_name();
            let skip = name.to_string_lossy().starts_with('.') || name == "node_modules" || name == "target";
            if !skip && e.file_type().is_ok_and(|t| t.is_dir()) {
                next.push_back((e.path(), depth + 1));
            }
        }
    }
}

/// Run as the helper if that's what this process was started for: its exit code. Call before
/// anything else in main.
pub fn helper() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    let first = args.next()?;
    if first == INNER {
        // Already limited. std's own Command starts the program, so .cmd files are quoted safely.
        let program = args.next()?;
        let mut cmd = Command::new(program);
        cmd.args(args);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // no console window
        return Some(match cmd.status() {
            Ok(s) => s.code().unwrap_or(1),
            Err(e) => { eprintln!("{e}"); 1 }
        });
    }
    if first != FLAG {
        return None;
    }
    let run = parse(args).ok_or_else(|| "bad arguments".to_string()).and_then(|(deny, program)| {
        #[cfg(all(windows, feature = "local-build"))]
        guard_build_host()?;
        platform::run(&deny, &program)
    });
    Some(run.unwrap_or_else(|e| {
        eprintln!("Luna couldn't limit what this agent can change, so it wasn't started ({e}).");
        REFUSED
    }))
}

#[cfg(not(windows))]
mod platform {
    pub fn run(_: &[std::path::PathBuf], _: &[std::ffi::OsString]) -> Result<i32, String> {
        Err("this needs Windows".into())
    }
}

#[cfg(windows)]
mod platform {
    use super::INNER;
    use std::ffi::{OsStr, OsString};
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Security::Authorization::*;
    use windows_sys::Win32::Security::*;
    use windows_sys::Win32::Storage::FileSystem::*;
    use windows_sys::Win32::System::Console::*;
    use windows_sys::Win32::System::JobObjects::*;
    #[cfg(feature = "local-build")]
    use windows_sys::Win32::System::{IO::*, SystemServices::JOB_OBJECT_MSG_NEW_PROCESS};
    use windows_sys::Win32::System::Threading::*;

    #[cfg(feature = "local-build")]
    mod build_gate;
    #[cfg(feature = "local-build")]
    pub(super) use build_gate::{attach as attach_build_gate, check_agent_launch, release_agents, seal_agents, with_quiet_build};

    #[cfg(feature = "local-build")]
    pub(super) fn new_private_build_grant(path: &Path) -> std::io::Result<std::fs::File> {
        use std::os::windows::io::FromRawHandle;
        unsafe {
            let mut sd = null_mut();
            let sddl = wide(OsStr::new(super::NO_AGENTS_FILE));
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), 1, &mut sd, null_mut()) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            let attrs = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 };
            let h = CreateFileW(wide(path.as_os_str()).as_ptr(), GENERIC_WRITE, 0, &attrs, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, null_mut());
            let failed = std::io::Error::last_os_error();
            LocalFree(sd as _);
            if h == INVALID_HANDLE_VALUE { Err(failed) } else { Ok(std::fs::File::from_raw_handle(h as _)) }
        }
    }

    const WRITES: u32 = FILE_WRITE_DATA | FILE_APPEND_DATA | FILE_WRITE_EA | FILE_WRITE_ATTRIBUTES | DELETE | FILE_DELETE_CHILD | WRITE_DAC | WRITE_OWNER;

    /// Do something with what an agent's token may read.
    #[cfg(all(test, feature = "local-build"))]
    pub(crate) fn as_agent<T>(what: impl FnOnce() -> T) -> T {
        unsafe {
            let mine = own_token().unwrap();
            let off = SID_AND_ATTRIBUTES { Sid: sid(NOT_AGENTS).unwrap(), Attributes: 0 };
            let mut limited = null_mut();
            let made = CreateRestrictedToken(mine.0, WRITE_RESTRICTED, 1, &off, 0, null(), 0, null(), &mut limited);
            assert_ne!(made, 0, "{}", last("agent token"));
            let limited = Handle(limited);
            assert_ne!(ImpersonateLoggedOnUser(limited.0), 0, "{}", last("agent token"));
            let got = what();
            assert_ne!(RevertToSelf(), 0, "{}", last("agent token"));
            got
        }
    }

    fn agent_lifetime_job() -> Result<Handle, String> {
        unsafe {
            let job = Handle(CreateJobObjectW(null(), null()));
            if job.0.is_null() { return Err(last("job")); }
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, &limits as *const _ as _, size_of_val(&limits) as u32) == 0 { return Err(last("job")); }
            Ok(job)
        }
    }

    // winnt.h's group attributes
    const GROUP_ENABLED: u32 = 0x4;
    const GROUP_DENY_ONLY: u32 = 0x10;
    const GROUP_INTEGRITY: u32 = 0x20;
    const GROUP_LOGON: u32 = 0xC000_0000;

    #[cfg(feature = "local-build")]
    const NOT_AGENTS: &str = "S-1-2-0";

    #[cfg(feature = "local-build")]
    fn own_token() -> Result<Handle, String> {
        let mut mine = null_mut();
        let access = TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_DEFAULT;
        if unsafe { OpenProcessToken(GetCurrentProcess(), access, &mut mine) } == 0 { return Err(last("token")); }
        Ok(Handle(mine))
    }

    #[cfg(feature = "local-build")]
    pub(super) fn guard() -> Result<(), String> {
        let mine = own_token()?;
        guard_process(unsafe { GetCurrentProcess() }, &mine)?;
        // Threads made from now on, and programs Luna starts, are closed to agents the same way:
        // widgets and Settings are drawn by her web view, in processes of its own.
        unsafe {
            let sd = gate_permissions()?;
            let (mut present, mut dacl, mut defaulted) = (0, null_mut(), 0);
            GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted);
            let default = TOKEN_DEFAULT_DACL { DefaultDacl: dacl };
            let ok = present != 0 && !dacl.is_null()
                && SetTokenInformation(mine.0, TokenDefaultDacl, &default as *const _ as _, size_of::<TOKEN_DEFAULT_DACL>() as u32) != 0;
            let failed = last("default permissions");
            LocalFree(sd as _);
            if ok { Ok(()) } else { Err(failed) }
        }
    }

    /// Windows and `NOT_AGENTS` may do anything; anyone may see that it runs and wait for it
    /// (0x101000: SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION). OW: an owner could otherwise
    /// always change these permissions, and agents run as the owner.
    #[cfg(feature = "local-build")]
    fn gate_permissions() -> Result<PSECURITY_DESCRIPTOR, String> {
        let sddl = format!("D:P(A;;GA;;;SY)(A;;GA;;;{NOT_AGENTS})(A;;0x101000;;;WD)(A;;RC;;;OW)");
        let mut sd = null_mut();
        let ok = unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(OsStr::new(&sddl)).as_ptr(), 1, &mut sd, null_mut()) };
        if ok == 0 { Err(last("process permissions")) } else { Ok(sd) }
    }

    /// Admit Windows and `NOT_AGENTS` only; anyone may still see that it runs and wait for it.
    #[cfg(feature = "local-build")]
    fn guard_process(process: HANDLE, mine: &Handle) -> Result<(), String> {
        let gate = sid(NOT_AGENTS)?;
        let groups = info(mine.0, TokenGroups)?;
        let groups = groups.as_ptr() as *const TOKEN_GROUPS;
        let groups = unsafe { std::slice::from_raw_parts((*groups).Groups.as_ptr(), (*groups).GroupCount as usize) };
        let has = groups.iter().any(|g| g.Attributes & GROUP_ENABLED != 0 && unsafe { EqualSid(g.Sid, gate) } != 0);
        unsafe { LocalFree(gate as _) };
        if !has { return Err("this sign-in isn't in Windows' LOCAL group".into()); }
        unsafe {
            let sd = gate_permissions()?;
            let ok = SetKernelObjectSecurity(process, DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION, sd);
            let failed = last("process permissions");
            LocalFree(sd as _);
            if ok == 0 { Err(failed) } else { Ok(()) }
        }
    }

    fn wide(s: &OsStr) -> Vec<u16> { s.encode_wide().chain([0]).collect() }
    fn last(what: &str) -> String { format!("{what}: {}", std::io::Error::last_os_error()) }

    /// A SID from its text, kept for the helper's short life.
    fn sid(text: &str) -> Result<PSID, String> {
        let mut out = null_mut();
        let ok = unsafe { ConvertStringSidToSidW(wide(OsStr::new(text)).as_ptr(), &mut out) };
        if ok == 0 { Err(last("SID")) } else { Ok(out) }
    }
    fn sid_text(sid: PSID) -> Result<String, String> {
        let mut out = null_mut();
        if unsafe { ConvertSidToStringSidW(sid, &mut out) } == 0 { return Err(last("SID text")); }
        let len = (0..).take_while(|i| unsafe { *out.add(*i) } != 0).count();
        let s = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(out, len) });
        unsafe { LocalFree(out as _) };
        Ok(s)
    }
    /// The agents' own SID: what protected folders refuse. S-1-9 is the resource-manager
    /// authority, never a user or group, so nothing else on the computer is affected.
    const AGENT: &str = "S-1-9-1-1280659009-1096109396-1398751045";
    /// The owner of a file may always change its permissions, unless they're given to
    /// "owner rights" by name: then the refusal above comes first, for an agent only.
    const OWNER_RIGHTS: &str = "S-1-3-4";

    struct Handle(HANDLE);
    impl Drop for Handle { fn drop(&mut self) { unsafe { CloseHandle(self.0); } } }

    /// Open a folder and keep it: nobody can delete or rename it, or a folder above it,
    /// meanwhile. `link`: the link itself rather than where it leads.
    fn hold(path: &Path, link: bool) -> Result<Handle, String> {
        let flags = FILE_FLAG_BACKUP_SEMANTICS | if link { FILE_FLAG_OPEN_REPARSE_POINT } else { 0 };
        // (Windows only honours sharing for a handle that asks for more than attributes)
        let access = FILE_READ_ATTRIBUTES | FILE_LIST_DIRECTORY | if link { 0 } else { READ_CONTROL | WRITE_DAC };
        // DELETE isn't shared, so holding it is what blocks deleting and renaming.
        let h = unsafe { CreateFileW(wide(path.as_os_str()).as_ptr(), access,
            FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, flags, null_mut()) };
        if h == INVALID_HANDLE_VALUE { Err(last(&path.display().to_string())) } else { Ok(Handle(h)) }
    }

    /// Refuse agents any change to a folder and everything in it, unless it's set already.
    fn protect(folder: &Handle, agent: PSID, owner: PSID) -> Result<(), String> {
        const DENY: (u32, u8) = (WRITES, 1);
        const ALLOW: (u32, u8) = (READ_CONTROL | WRITE_DAC, 0);
        unsafe {
            let (mut old, mut sd): (*mut ACL, PSECURITY_DESCRIPTOR) = (null_mut(), null_mut());
            let r = GetSecurityInfo(folder.0, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, null_mut(), null_mut(), &mut old, null_mut(), &mut sd);
            if r != 0 { return Err(format!("reading permissions: {r}")); }
            let both = (OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE) as u8;
            let there = |who: PSID, (mask, kind): (u32, u8)| !old.is_null() && (0..(*old).AceCount as u32).any(|i| {
                let mut ace = null_mut();
                if GetAce(old, i, &mut ace) == 0 { return false; }
                let ace = ace as *const ACCESS_ALLOWED_ACE;
                (*ace).Header.AceType == kind && (*ace).Header.AceFlags & both == both && (*ace).Header.AceFlags & INHERIT_ONLY_ACE as u8 == 0
                    && (*ace).Mask & mask == mask && EqualSid(&(*ace).SidStart as *const u32 as PSID, who) != 0
            });
            let mut done = 0;
            if !there(agent, DENY) || !there(owner, ALLOW) {
                let entry = |who: PSID, (mask, _): (u32, u8), mode| EXPLICIT_ACCESS_W {
                    grfAccessPermissions: mask,
                    grfAccessMode: mode,
                    grfInheritance: SUB_CONTAINERS_AND_OBJECTS_INHERIT,
                    Trustee: TRUSTEE_W { pMultipleTrustee: null_mut(), MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
                        TrusteeForm: TRUSTEE_IS_SID, TrusteeType: TRUSTEE_IS_UNKNOWN, ptstrName: who as _ },
                };
                let entries = [entry(agent, DENY, DENY_ACCESS), entry(owner, ALLOW, GRANT_ACCESS)];
                let mut acl = null_mut();
                done = SetEntriesInAclW(2, entries.as_ptr(), old, &mut acl);
                if done == 0 {
                    done = SetSecurityInfo(folder.0, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, null_mut(), null_mut(), acl, null());
                    LocalFree(acl as _);
                }
            }
            LocalFree(sd as _);
            if done == 0 { Ok(()) } else { Err(format!("setting permissions: {done}")) }
        }
    }

    fn info(token: HANDLE, class: TOKEN_INFORMATION_CLASS) -> Result<Vec<u64>, String> {
        let mut len = 0;
        unsafe { GetTokenInformation(token, class, null_mut(), 0, &mut len) };
        let mut buf = vec![0u64; len as usize / 8 + 1];
        if unsafe { GetTokenInformation(token, class, buf.as_mut_ptr() as _, len, &mut len) } == 0 { return Err(last("token")); }
        Ok(buf)
    }

    /// End WSL whenever something in this job starts it, for as long as the helper runs.
    #[cfg(feature = "local-build")]
    fn refuse_wsl(job: &Handle) -> Result<(), String> {
        let port = unsafe { CreateIoCompletionPort(INVALID_HANDLE_VALUE, null_mut(), 0, 1) };
        if port.is_null() { return Err(last("watch")); }
        let to = JOBOBJECT_ASSOCIATE_COMPLETION_PORT { CompletionKey: null_mut(), CompletionPort: port };
        if unsafe { SetInformationJobObject(job.0, JobObjectAssociateCompletionPortInformation, &to as *const _ as _, size_of_val(&to) as u32) } == 0 { return Err(last("watch")); }
        let port = port as usize; // (kept open: the helper's end closes it)
        std::thread::spawn(move || loop {
            let (mut what, mut key, mut about) = (0, 0, null_mut());
            if unsafe { GetQueuedCompletionStatus(port as HANDLE, &mut what, &mut key, &mut about, INFINITE) } == 0 { return; }
            if what != JOB_OBJECT_MSG_NEW_PROCESS { continue; }
            // for this message, "about" is the new process's id
            let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE, 0, about as usize as u32) };
            if process.is_null() { continue; }
            let process = Handle(process);
            let (mut path, mut len) = ([0u16; 1024], 1024);
            if unsafe { QueryFullProcessImageNameW(process.0, 0, path.as_mut_ptr(), &mut len) } != 0
                && super::opens_wsl(&String::from_utf16_lossy(&path[..len as usize])) {
                unsafe { TerminateProcess(process.0, super::REFUSED as u32) };
            }
        });
        Ok(())
    }

    pub fn run(deny: &[PathBuf], program: &[OsString]) -> Result<i32, String> {
        let (own, owner) = (sid(AGENT)?, sid(OWNER_RIGHTS)?);
        // One helper changes permissions at a time: they read, then write, a folder's list.
        let mutex = Handle(unsafe { CreateMutexW(null(), 0, wide(OsStr::new("Local\\LunaWriteScope")).as_ptr()) });
        if mutex.0.is_null() { return Err(last("lock")); }
        if !matches!(unsafe { WaitForSingleObject(mutex.0, 30_000) }, WAIT_OBJECT_0 | WAIT_ABANDONED) { return Err("another agent is still starting".into()); }
        let mut held = vec![];
        let protected = (|| {
            for path in deny {
                let folder = hold(path, false)?;
                protect(&folder, own, owner).map_err(|e| format!("{}: {e}", path.display()))?;
                held.push(folder);
                // a link on the way (Luna's own folder can be one) must keep leading there
                for part in path.ancestors() {
                    if part.symlink_metadata().is_ok_and(|m| std::os::windows::fs::MetadataExt::file_attributes(&m) & FILE_ATTRIBUTE_REPARSE_POINT != 0) {
                        held.push(hold(part, true)?);
                    }
                }
            }
            Ok::<_, String>(())
        })();
        unsafe { ReleaseMutex(mutex.0) };
        protected?;

        unsafe {
            let mut mine = null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_DEFAULT, &mut mine) == 0 { return Err(last("token")); }
            let mine = Handle(mine);
            let groups = info(mine.0, TokenGroups)?;
            let groups = groups.as_ptr() as *const TOKEN_GROUPS;
            let groups = std::slice::from_raw_parts((*groups).Groups.as_ptr(), (*groups).GroupCount as usize);
            let user = info(mine.0, TokenUser)?;
            let user = (*(user.as_ptr() as *const TOKEN_USER)).User.Sid;
            // Everyone and RESTRICTED: what devices (NUL) and shared system objects grant.
            let mut may = vec![own, sid("S-1-5-12")?, sid("S-1-1-0")?];
            for g in groups {
                let on = |f: u32| g.Attributes & f == f;
                // the logon session owns the desktop; without it a program can't even start
                let normal = on(GROUP_ENABLED) && !on(GROUP_DENY_ONLY) && !on(GROUP_INTEGRITY);
                if on(GROUP_LOGON) || normal { may.push(g.Sid); }
            }
            may.push(user);
            let list: Vec<_> = may.iter().map(|s| SID_AND_ATTRIBUTES { Sid: *s, Attributes: 0 }).collect();
            let mut limited = null_mut();
            // The shared launch gate admits LOCAL, which must be deny-only in
            // the agent token. Only the trusted helper can enroll an agent.
            #[cfg(feature = "local-build")]
            let off = [SID_AND_ATTRIBUTES { Sid: sid("S-1-2-0")?, Attributes: 0 }];
            #[cfg(not(feature = "local-build"))]
            let off: [SID_AND_ATTRIBUTES; 0] = [];
            let disabled = if off.is_empty() { null() } else { off.as_ptr() };
            if CreateRestrictedToken(mine.0, WRITE_RESTRICTED, off.len() as u32, disabled, 0, null(), list.len() as u32, list.as_ptr(), &mut limited) == 0 { return Err(last("limited token")); }
            let limited = Handle(limited);
            // What the agent creates for itself (pipes, events, threads) has to admit the scope,
            // or it can't use its own objects.
            let mut sddl = format!("D:(A;;GA;;;SY)(A;;GA;;;{})", sid_text(user)?);
            for s in groups.iter().filter(|g| g.Attributes & GROUP_LOGON == GROUP_LOGON).map(|g| g.Sid).chain([own]) {
                sddl += &format!("(A;;GA;;;{})", sid_text(s)?);
            }
            let mut sd = null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(OsStr::new(&sddl)).as_ptr(), 1, &mut sd, null_mut()) == 0 { return Err(last("default permissions")); }
            let (mut present, mut dacl, mut defaulted) = (0, null_mut(), 0);
            GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted);
            let default = TOKEN_DEFAULT_DACL { DefaultDacl: dacl };
            if SetTokenInformation(limited.0, TokenDefaultDacl, &default as *const _ as _, size_of::<TOKEN_DEFAULT_DACL>() as u32) == 0 { return Err(last("default permissions")); }

            let job = agent_lifetime_job()?;

            #[cfg(feature = "local-build")]
            refuse_wsl(&job)?;
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let mut line: Vec<u16> = vec![];
            quote(&mut line, exe.as_os_str());
            for a in std::iter::once(OsStr::new(INNER)).chain(program.iter().map(|a| a.as_os_str())) {
                line.push(b' ' as u16);
                quote(&mut line, a);
            }
            line.push(0);
            let mut start: STARTUPINFOW = std::mem::zeroed();
            start.cb = size_of::<STARTUPINFOW>() as u32;
            start.dwFlags = STARTF_USESTDHANDLES;
            (start.hStdInput, start.hStdOutput, start.hStdError) = (GetStdHandle(STD_INPUT_HANDLE), GetStdHandle(STD_OUTPUT_HANDLE), GetStdHandle(STD_ERROR_HANDLE));
            for h in [start.hStdInput, start.hStdOutput, start.hStdError] { SetHandleInformation(h, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT); }
            let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 };
            let mut started: PROCESS_INFORMATION = std::mem::zeroed();
            if CreateProcessAsUserW(limited.0, null(), line.as_mut_ptr(), &sa, &sa, 1, CREATE_SUSPENDED | CREATE_NO_WINDOW, null(), null(), &start, &mut started) == 0 { return Err(last("start")); }
            let (process, thread) = (Handle(started.hProcess), Handle(started.hThread));
            // Enroll the suspended process before adding its nested lifetime job.
            #[cfg(feature = "local-build")]
            let host = match build_gate::admit(process.0) {
                Ok(host) => host,
                Err(e) => {
                    TerminateProcess(process.0, 1);
                    return Err(e);
                }
            };
            if AssignProcessToJobObject(job.0, process.0) == 0 {
                let e = last("job");
                TerminateProcess(process.0, 1);
                return Err(e);
            }
            ResumeThread(thread.0);
            // Let go of the pipes: the agent closing its side must reach Luna.
            for h in [start.hStdInput, start.hStdOutput, start.hStdError] { CloseHandle(h); }
            #[cfg(feature = "local-build")]
            build_gate::wait_for_agent(&process, &host, &job);
            #[cfg(not(feature = "local-build"))]
            WaitForSingleObject(process.0, INFINITE);
            let mut code = 1;
            GetExitCodeProcess(process.0, &mut code);
            drop(held);
            Ok(code as i32)
        }
    }

    /// One argument, quoted the way programs' C runtimes read them back.
    fn quote(out: &mut Vec<u16>, arg: &OsStr) {
        let (q, b) = (b'"' as u16, b'\\' as u16);
        out.push(q);
        let mut slashes = 0;
        for c in arg.encode_wide() {
            if c == b { slashes += 1; } else {
                if c == q { out.extend(std::iter::repeat_n(b, slashes + 1)); }
                slashes = 0;
            }
            out.push(c);
        }
        out.extend(std::iter::repeat_n(b, slashes));
        out.push(q);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Luna's settings folder can be a link into a folder that's also a project. The widgets
    /// installed there are covered by it, and must not be held one by one as well.
    #[cfg(unix)]
    #[test]
    fn installed_widgets_seen_through_a_project_are_not_held_again() {
        let _env = crate::tests::isolate_config();
        let top = std::env::temp_dir().join(format!("luna-scope-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        let widget = |at: &Path| {
            std::fs::create_dir_all(at).unwrap();
            for f in ["kind.json", "view.html"] { std::fs::write(at.join(f), "{}").unwrap(); }
        };
        widget(&top.join("data/profile/kinds/todo"));
        widget(&top.join("My Widget"));
        let link = top.join("elsewhere");
        std::os::unix::fs::symlink(top.join("data/profile"), &link).unwrap();
        let before = ["LUNA_KINDS", "LUNA_WIDGET_WORKSPACES"].map(|k| (k, std::env::var_os(k)));
        std::env::set_var("LUNA_KINDS", link.join("kinds"));
        std::env::set_var("LUNA_WIDGET_WORKSPACES", link.join("widget-workspaces"));
        let held = protected(&[top.to_str().unwrap()]);
        for (k, v) in before { if let Some(v) = v { std::env::set_var(k, v); } else { std::env::remove_var(k); } }
        assert!(held.contains(&link.join("kinds")) && held.contains(&top.join("My Widget")), "{held:?}");
        assert!(!held.iter().any(|h| h.ends_with("todo")), "{held:?}");
        let _ = std::fs::remove_dir_all(top);
    }

    #[test]
    fn the_helper_reads_back_what_to_protect_and_never_the_agents_own_arguments() {
        let deny = [PathBuf::from("C:/a b"), PathBuf::from("D:/kinds")];
        let mut args = helper_args(&deny, Path::new("pi.cmd")).into_iter().skip(1).collect::<Vec<_>>();
        args.extend(["--".into(), "x".into()]);
        let (back, program) = parse(args.into_iter()).unwrap();
        assert_eq!(back, deny);
        assert_eq!(program, ["pi.cmd", "--", "x"].map(OsString::from));
        assert!(parse(["--", "pi"].map(OsString::from).into_iter()).is_none(), "nothing protected");
        assert!(parse(["C:/a", "--"].map(OsString::from).into_iter()).is_none(), "nothing to run");
        assert!(parse(["C:/a", "pi"].map(OsString::from).into_iter()).is_none(), "no separator");
    }

    #[test]
    fn widget_packages_in_a_project_are_found_but_ordinary_folders_are_not() {
        let root = std::env::temp_dir().join(format!("luna-packages-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (dir, files) in [("Music/youtube-music", &["kind.json", "view.html"][..]), ("src", &["view.html"]), ("node_modules/x", &["kind.json", "view.html"])] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
            for f in files { std::fs::write(root.join(dir).join(f), "{}").unwrap(); }
        }
        let mut found = vec![];
        packages(&root, &mut found);
        assert_eq!(found, [root.join("Music").join("youtube-music")]);
        let _ = std::fs::remove_dir_all(root);
    }
}

//! Windows launch admission shared by Luna's own build runner and the agent helper.
//! Keep the admission lock while a suspended agent joins the tracked job.
use super::*;
use std::sync::OnceLock;
use windows_sys::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};

const ENV: &str = "LUNA_BUILD_GATE";
const HOST: &str = "LUNA_BUILD_HOST";
use crate::write_scope::LAUNCH_PAUSED as CLOSED;

fn gate_id() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    let status = unsafe { BCryptGenRandom(null_mut(), bytes.as_mut_ptr(), bytes.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    if status != 0 { return Err(format!("Could not create an agent gate ({status}).")); }
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

struct Gate {
    name: String,
    mutex: Handle,
    open: Handle,
    agents: Handle,
}

// Owned kernel handles may be used from any thread. A mutex acquisition, unlike the handle
// itself, is thread-affine; Locked cannot be sent to a different thread (it borrows a raw handle).
unsafe impl Send for Gate {}
unsafe impl Sync for Gate {}

struct Locked<'a>(&'a Handle);
impl Drop for Locked<'_> {
    fn drop(&mut self) { unsafe { ReleaseMutex(self.0.0); } }
}

fn handle(h: HANDLE, what: &str) -> Result<Handle, String> {
    if h.is_null() { Err(last(what)) } else { Ok(Handle(h)) }
}

impl Gate {
    fn address(name: &str, part: &str) -> Vec<u16> {
        wide(OsStr::new(&format!("Local\\LunaBuild-{name}-{part}")))
    }

    fn create() -> Result<Self, String> {
        let name = gate_id()?;
        // No access for agent tokens (LOCAL is disabled), including owner-implied ACL changes.
        let text = wide(OsStr::new("D:P(A;;GA;;;SY)(A;;GA;;;S-1-2-0)(A;;RC;;;OW)"));
        let mut sd = null_mut();
        if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(), 1, &mut sd, null_mut()) } == 0 {
            return Err(last("agent gate permissions"));
        }
        let attrs = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 };
        let create = |value, label| -> Result<Handle, String> {
            let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
            let h = handle(value, label)?;
            if existed { Err("A agent gate with that name already exists.".into()) } else { Ok(h) }
        };
        let result = (|| unsafe {
            SetLastError(ERROR_SUCCESS);
            let mutex = create(CreateMutexW(&attrs, 0, Self::address(&name, "lock").as_ptr()), "create agent lock")?;
            SetLastError(ERROR_SUCCESS);
            let open = create(CreateEventW(&attrs, 1, 1, Self::address(&name, "open").as_ptr()), "create launch signal")?;
            SetLastError(ERROR_SUCCESS);
            let agents = create(CreateJobObjectW(&attrs, Self::address(&name, "agents").as_ptr()), "create build agent job")?;
            Ok(Self { name, mutex, open, agents })
        })();
        unsafe { LocalFree(sd as _); }
        result
    }

    fn connect(name: String) -> Result<Self, String> {
        if name.len() != 32 || !name.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Luna's agent gate is unavailable.".into());
        }
        unsafe {
            // SYNCHRONIZE and modify-state rights for the mutex and event; JOB_OBJECT_ASSIGN_PROCESS.
            let mutex = handle(OpenMutexW(0x0010_0001, 0, Self::address(&name, "lock").as_ptr()), "open agent lock")?;
            let open = handle(OpenEventW(0x0010_0002, 0, Self::address(&name, "open").as_ptr()), "open launch signal")?;
            let agents = handle(OpenJobObjectW(1, 0, Self::address(&name, "agents").as_ptr()), "open build agent job")?;
            Ok(Self { name, mutex, open, agents })
        }
    }

    fn lock(&self) -> Result<Locked<'_>, String> {
        match unsafe { WaitForSingleObject(self.mutex.0, 5_000) } {
            WAIT_OBJECT_0 => Ok(Locked(&self.mutex)),
            WAIT_ABANDONED => {
                unsafe {
                    let sealed = ResetEvent(self.open.0);
                    ReleaseMutex(self.mutex.0);
                    if sealed == 0 { return Err(last("seal the interrupted agent gate")); }
                }
                Err("The agent gate closed unexpectedly. Restart Luna before trying again.".into())
            }
            _ => Err("Luna couldn't lock the agent gate.".into()),
        }
    }

    fn is_open(&self) -> Result<bool, String> {
        match unsafe { WaitForSingleObject(self.open.0, 0) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(last("check agent launch signal")),
        }
    }

    fn reopen(&self) -> Result<(), String> {
        if unsafe { SetEvent(self.open.0) } == 0 { Err(last("resume agent launches")) } else { Ok(()) }
    }

    fn seal(&self) -> Result<(), String> {
        let _lock = self.lock()?;
        if !self.is_open()? { return Err(CLOSED.into()); }
        if unsafe { ResetEvent(self.open.0) } == 0 { return Err(last("pause agent launches")); }
        Ok(())
    }

    fn active(&self) -> Result<u32, String> {
        let mut counts: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
        let ok = unsafe { QueryInformationJobObject(self.agents.0, JobObjectBasicAccountingInformation,
            (&mut counts as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(), std::mem::size_of_val(&counts) as u32, null_mut()) };
        // If we can't determine the job state, preserve the closed gate until restart.
        if ok == 0 { return Err(last("count running Luna agents")); }
        Ok(counts.ActiveProcesses)
    }

    fn wait_until_quiet(&self, timeout: std::time::Duration) -> Result<(), String> {
        let started = std::time::Instant::now();
        while self.active()? != 0 {
            if started.elapsed() >= timeout {
                // No build has started, so it is safe to resume ordinary admission.
                self.finish()?;
                return Err("Another Luna agent is still running, or this chat's agent did not finish stopping. Nothing was started.".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        Ok(())
    }

    fn finish(&self) -> Result<(), String> {
        let _lock = self.lock()?;
        self.reopen()
    }

    fn admit(&self, process: HANDLE) -> Result<(), String> {
        let _lock = self.lock()?;
        if !self.is_open()? { return Err(CLOSED.into()); }
        if unsafe { AssignProcessToJobObject(self.agents.0, process) } == 0 {
            return Err(last("track this agent during builds"));
        }
        Ok(())
    }
}

fn current() -> Result<&'static Gate, String> {
    static GATE: OnceLock<Result<Gate, String>> = OnceLock::new();
    GATE.get_or_init(Gate::create).as_ref().map_err(Clone::clone)
}

pub(in crate::write_scope) fn check_agent_launch() -> Result<(), String> {
    if current()?.is_open()? { Ok(()) } else { Err(CLOSED.into()) }
}

pub(in crate::write_scope) fn attach(cmd: &mut std::process::Command) {
    // Even after an initialization failure, the helper sees an empty name and refuses to run.
    cmd.env(ENV, current().ok().map(|g| g.name.as_str()).unwrap_or_default());
    cmd.env(HOST, std::process::id().to_string());
}

/// Track a suspended agent. Returns the Luna that started it, for `wait_for_agent`.
pub(super) fn admit(process: HANDLE) -> Result<Handle, String> {
    let name = std::env::var(ENV).map_err(|_| "Luna's agent gate is missing.")?;
    let host = std::env::var(HOST).ok().and_then(|id| id.parse().ok()).ok_or("Luna's own process is unknown.")?;
    // Opened before the gate: the gate goes when Luna does, so finding it afterwards means
    // this is still Luna, not another program Windows has since given her number.
    let host = handle(unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, host) }, "find Luna's own process")?;
    Gate::connect(name)?.admit(process)?;
    Ok(host)
}

/// Wait for the agent to end, or end it and all it started once Luna is gone. After a crash,
/// the next Luna has a new gate and couldn't count an agent that was left running.
pub(super) fn wait_for_agent(agent: &Handle, host: &Handle, job: &Handle) {
    let either = [agent.0, host.0];
    if unsafe { WaitForMultipleObjects(2, either.as_ptr(), 0, INFINITE) } != WAIT_OBJECT_0 {
        unsafe {
            TerminateJobObject(job.0, 1);
            WaitForSingleObject(agent.0, 5_000);
        }
    }
}

const DRAIN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

fn prepare_quiet(gate: &Gate, timeout: std::time::Duration, stop_idle_chat: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    // Seal new launches before inspecting or stopping the requesting chat.
    gate.seal()?;
    if let Err(e) = stop_idle_chat() {
        gate.finish()?;
        return Err(e);
    }
    gate.wait_until_quiet(timeout)
}

pub(in crate::write_scope) fn with_quiet_build<T>(stop_idle_chat: impl FnOnce() -> Result<(), String>, action: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    /// Reopen once the build has ended, including when review stops early.
    struct Reopen(&'static Gate);
    impl Drop for Reopen {
        fn drop(&mut self) {
            // (the build's own result still matters more than this)
            if let Err(e) = self.0.finish() { crate::util::log(&format!("agent starts stay paused: {e}")); }
        }
    }
    let gate = current()?;
    prepare_quiet(gate, DRAIN_TIMEOUT, stop_idle_chat)?;
    let _reopen = Reopen(gate);
    action()
}

/// No agent runs and none can start, from Ok until `release_agents`.
pub(in crate::write_scope) fn seal_agents(rest: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    prepare_quiet(current()?, DRAIN_TIMEOUT, rest)
}

pub(in crate::write_scope) fn release_agents() -> Result<(), String> {
    current()?.finish()
}

/// The whole of a private view, for the tests below: Luna's own opens and closes in two steps.
#[cfg(test)]
fn with_private_view(gate: &Gate, timeout: std::time::Duration,
    stop_idle_chat: impl FnOnce() -> Result<(), String>, still_current: impl FnOnce() -> bool,
    display_and_clear: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    prepare_quiet(gate, timeout, stop_idle_chat)?;
    if !still_current() {
        gate.finish()?;
        return Err("Main Chat changed before the Inbox opened.".into());
    }
    // There is intentionally no drop guard to reopen after an unconfirmed close.
    display_and_clear()?;
    gate.finish()
}

#[cfg(test)]
#[test]
fn gate_rejects_new_admission_while_sealed_and_reopens() {
    let gate = Gate::create().unwrap();
    let helper = Gate::connect(gate.name.clone()).unwrap();
    assert!(helper.is_open().unwrap());
    gate.seal().unwrap();
    assert!(!helper.is_open().unwrap());
    assert_eq!(helper.admit(null_mut()).unwrap_err(), CLOSED);
    assert_eq!(gate.active().unwrap(), 0);
    gate.finish().unwrap();
    assert!(helper.is_open().unwrap());
}

#[cfg(test)]
fn try_inbox(gate: &Gate, display_and_clear: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    with_private_view(gate, std::time::Duration::ZERO, || Ok(()), || true, display_and_clear)
}

/// The Gmail screens' own way in and out, on Luna's one real gate.
#[cfg(test)]
#[test]
fn gate_rejects_new_admission_from_opening_an_inbox_until_it_is_closed() {
    use crate::write_scope::{check_agent_launch, close_private_view, open_private_view};
    assert_eq!(open_private_view(|| Err("busy".into())), Err("busy".into()));
    check_agent_launch().unwrap();
    open_private_view(|| Ok(())).unwrap();
    assert!(check_agent_launch().unwrap_err().contains("private things"));
    let late = suspended();
    assert_eq!(current().unwrap().admit(std::os::windows::io::AsRawHandle::as_raw_handle(&late.0)).unwrap_err(), CLOSED);
    open_private_view(|| panic!("already open")).unwrap();
    assert!(crate::write_scope::with_quiet_build(|| Ok(()), || Ok(())).is_err(), "no build meanwhile");
    assert!(!current().unwrap().is_open().unwrap(), "a refused build must not let agents back in");
    close_private_view().unwrap();
    close_private_view().unwrap();
    check_agent_launch().unwrap();
    // closing an inbox that isn't open leaves a build's pause alone
    crate::write_scope::with_quiet_build(|| Ok(()), || { close_private_view()?; assert!(!current()?.is_open()?); Ok(()) }).unwrap();
}

#[cfg(test)]
#[test]
fn gate_rejects_new_admission_while_checking_view_preconditions() {
    use std::time::Duration;
    let gate = Gate::create().unwrap();
    let helper = Gate::connect(gate.name.clone()).unwrap();
    let not_shown = || panic!("the private view must not open");
    let outcome = with_private_view(&gate, Duration::ZERO, || {
        assert!(!helper.is_open().unwrap());
        Err("Chat is still working".into())
    }, || panic!("a refusal stops preparation"), not_shown);
    assert_eq!(outcome, Err("Chat is still working".into()));
    assert!(helper.is_open().unwrap());

    let outcome = with_private_view(&gate, Duration::ZERO, || Ok(()), || {
        assert!(!helper.is_open().unwrap());
        false
    }, not_shown);
    assert_eq!(outcome, Err("Main Chat changed before the Inbox opened.".into()));
    assert!(helper.is_open().unwrap());
}

// Windows creates a real, countable process, but its thread never runs.
#[cfg(test)]
struct Suspended(std::process::Child);

#[cfg(test)]
impl Drop for Suspended {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(test)]
fn suspended() -> Suspended {
    use std::os::windows::process::CommandExt;
    Suspended(std::process::Command::new(std::env::current_exe().unwrap())
        .creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW).spawn().unwrap())
}

#[cfg(test)]
#[test]
fn gate_rejects_new_admission_during_inbox() {
    use std::os::windows::io::AsRawHandle;
    let gate = Gate::create().unwrap();
    let helper = Gate::connect(gate.name.clone()).unwrap();
    let child = suspended();
    helper.admit(child.0.as_raw_handle()).unwrap();
    assert_eq!(gate.active().unwrap(), 1);
    assert!(try_inbox(&gate, || panic!("must not show anything while an agent is tracked")).is_err());
    assert!(helper.is_open().unwrap(), "a refusal before display can reopen admission");
    drop(child);

    let candidate = suspended();
    try_inbox(&gate, || {
        assert_eq!(gate.active().unwrap(), 0);
        assert_eq!(helper.admit(candidate.0.as_raw_handle()).unwrap_err(), CLOSED);
        assert_eq!(gate.active().unwrap(), 0, "the rejected process never joined the job");
        Ok(()) // Test stand-in for confirmed teardown of the view.
    }).unwrap();
    helper.admit(candidate.0.as_raw_handle()).unwrap();
    assert_eq!(gate.active().unwrap(), 1, "the same process is admitted after teardown");
    drop(candidate);

    assert_eq!(try_inbox(&gate, || Err("view did not confirm teardown".into())),
        Err("view did not confirm teardown".into()));
    assert_eq!(helper.admit(null_mut()).unwrap_err(), CLOSED);
    assert!(try_inbox(&gate, || panic!("no second display without confirmed teardown")).is_err());
}

#[cfg(test)]
#[test]
fn gate_rejects_new_admission_after_view_unwinds() {
    use std::os::windows::io::AsRawHandle;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    let gate = Gate::create().unwrap();
    let helper = Gate::connect(gate.name.clone()).unwrap();
    let candidate = suspended();
    let entered = std::cell::Cell::new(false);
    let interrupted = catch_unwind(AssertUnwindSafe(|| try_inbox(&gate, || {
        entered.set(true);
        panic!("synthetic failure before confirming that the view closed");
    })));
    assert!(interrupted.is_err());
    assert!(entered.get(), "the simulated failure occurred after entering the protected view");
    assert!(!gate.is_open().unwrap());
    assert_eq!(helper.admit(candidate.0.as_raw_handle()).unwrap_err(), CLOSED);
    assert_eq!(gate.active().unwrap(), 0);
}

#[cfg(test)]
#[test]
fn agent_lifetime_job_owner_close_clears_tracked_process() {
    use std::os::windows::io::AsRawHandle;
    use std::time::Duration;
    let gate = Gate::create().unwrap();
    let child = suspended();
    let process = child.0.as_raw_handle();
    let job = agent_lifetime_job().unwrap();
    // Same order as the real launcher: track the suspended process, then nest its
    // lifetime job. The probe never executes, and the cleanup guard is a fallback.
    gate.admit(process).unwrap();
    assert_ne!(unsafe { AssignProcessToJobObject(job.0, process) }, 0, "{}", last("nest agent lifetime job"));
    assert_eq!(gate.active().unwrap(), 1);
    assert_eq!(unsafe { WaitForSingleObject(process, 0) }, WAIT_TIMEOUT);
    gate.seal().unwrap();
    drop(job);
    assert_eq!(unsafe { WaitForSingleObject(process, 2_000) }, WAIT_OBJECT_0);
    gate.wait_until_quiet(Duration::from_secs(1)).unwrap();
    assert_eq!(gate.active().unwrap(), 0);
    assert!(!gate.is_open().unwrap(), "process cleanup alone must not reopen admission");
}

#[cfg(test)]
#[test]
fn gate_rejects_new_admission_after_lock_owner_exits() {
    let gate = Gate::create().unwrap();
    let helper = Gate::connect(gate.name.clone()).unwrap();
    std::thread::spawn(move || {
        // Simulate an interrupted owner without crashing the app or test runner.
        std::mem::forget(helper.lock().unwrap());
    }).join().unwrap();
    assert!(try_inbox(&gate, || panic!("must not display after an interrupted lock")).is_err());
    assert!(!gate.is_open().unwrap());
    assert_eq!(gate.admit(null_mut()).unwrap_err(), CLOSED);
}

/// The parts played by other processes in the crash tests below: this test program, started
/// again. Never runs by itself.
#[cfg(test)]
#[test]
#[ignore = "started by the crash tests"]
fn crash_part() {
    use std::os::windows::io::AsRawHandle;
    match std::env::var("LUNA_CRASH_PART").as_deref() {
        // Luna, with an agent running through her helper
        Ok("luna-agent") => {
            let mut helper = crash_command("helper");
            attach(&mut helper);
            helper.stderr(std::process::Stdio::null()); // (it outlives this test's end of the pipe, and says so)
            let _helper = helper.spawn().unwrap();
            loop { std::thread::park(); }
        }
        // Luna, with the Inbox open
        Ok("luna-view") => {
            let gate = current().unwrap();
            let _ = with_private_view(gate, DRAIN_TIMEOUT, || Ok(()), || true, || {
                println!("READY {} {}", gate.name, std::process::id());
                loop { std::thread::park(); }
            });
        }
        // The helper: as in `run`, with a suspended process for the agent
        Ok("helper") => {
            let agent = suspended();
            let process = Handle(unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, agent.0.id()) });
            let job = agent_lifetime_job().unwrap();
            let host = admit(agent.0.as_raw_handle()).unwrap();
            assert_ne!(unsafe { AssignProcessToJobObject(job.0, agent.0.as_raw_handle()) }, 0);
            println!("READY {} {}", std::env::var(ENV).unwrap(), agent.0.id());
            wait_for_agent(&process, &host, &job);
        }
        _ => panic!("this only runs as part of a crash test"),
    }
}

#[cfg(test)]
fn crash_command(part: &str) -> std::process::Command {
    let module = module_path!().split_once("::").unwrap().1;
    let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
    cmd.args(["--ignored", "--exact", "--nocapture", &format!("{module}::crash_part")]).env("LUNA_CRASH_PART", part);
    cmd
}

/// Start a stand-in Luna and wait until it's ready: Luna, her gate's name, and the process
/// it reports, which ends with this test whatever happens.
#[cfg(test)]
fn crash_luna(part: &str) -> (Suspended, String, Watched) {
    use std::io::BufRead;
    let mut luna = Suspended(crash_command(part).stdout(std::process::Stdio::piped()).spawn().unwrap());
    let out = std::io::BufReader::new(luna.0.stdout.take().unwrap());
    let ready = out.lines().map_while(Result::ok).find_map(|l| Some(l.split_once("READY ")?.1.to_owned())).expect("the stand-in Luna started");
    let (name, id) = ready.split_once(' ').unwrap();
    let process = handle(unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, 0, id.trim().parse().unwrap()) }, "watch the process").unwrap();
    (luna, name.to_owned(), Watched(process))
}

#[cfg(test)]
struct Watched(Handle);
#[cfg(test)]
impl Drop for Watched {
    fn drop(&mut self) { unsafe { TerminateProcess(self.0.0, 1); } }
}

#[cfg(test)]
#[test]
fn gate_rejects_new_admission_from_a_crashed_luna_and_her_agent_ends() {
    let (mut luna, name, agent) = crash_luna("luna-agent");
    assert_eq!(unsafe { WaitForSingleObject(agent.0.0, 300) }, WAIT_TIMEOUT, "it runs while Luna does");
    let before = Gate::connect(name.clone()).expect("Luna's gate is there while she runs");
    drop(before);
    luna.0.kill().unwrap(); // at once, with no chance to tidy up
    luna.0.wait().unwrap();
    assert_eq!(unsafe { WaitForSingleObject(agent.0.0, 5_000) }, WAIT_OBJECT_0, "no agent outlives Luna");
    // Luna, started again
    let gate = Gate::create().unwrap();
    assert_ne!(gate.name, name);
    try_inbox(&gate, || Ok(())).unwrap();
    assert!(Gate::connect(name).is_err(), "a late helper of the old Luna can't start an agent");
}

#[cfg(test)]
#[test]
fn gate_rejects_new_admission_after_luna_crashes_with_the_view_open() {
    let (mut luna, name, _watched) = crash_luna("luna-view");
    let helper = Gate::connect(name.clone()).unwrap();
    assert!(!helper.is_open().unwrap());
    luna.0.kill().unwrap();
    luna.0.wait().unwrap();
    // A helper already on its way still holds the old gate: it stays shut.
    let late = suspended();
    assert_eq!(helper.admit(std::os::windows::io::AsRawHandle::as_raw_handle(&late.0)).unwrap_err(), CLOSED);
    drop(helper);
    assert!(Gate::connect(name).is_err());
    // Luna, started again: agents may start, and nothing is left from before.
    let gate = Gate::create().unwrap();
    assert!(gate.is_open().unwrap());
    assert_eq!(gate.active().unwrap(), 0);
}

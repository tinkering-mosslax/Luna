//! Windows launch admission shared by Luna's own build runner and the agent helper.
//! Keep the admission lock while a suspended agent joins the tracked job.
use super::*;
use std::sync::OnceLock;
use windows_sys::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};

const ENV: &str = "LUNA_BUILD_GATE";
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
}

pub(super) fn admit(process: HANDLE) -> Result<(), String> {
    let name = std::env::var(ENV).map_err(|_| "Luna's agent gate is missing.")?;
    Gate::connect(name)?.admit(process)
}

fn quiet_gate(stop_idle_chat: impl FnOnce() -> Result<(), String>) -> Result<&'static Gate, String> {
    let gate = current()?;
    // Seal new launches before inspecting or stopping the requesting chat.
    gate.seal()?;
    if let Err(e) = stop_idle_chat() {
        gate.finish()?;
        return Err(e);
    }
    gate.wait_until_quiet(std::time::Duration::from_secs(5))?;
    Ok(gate)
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
    let _reopen = Reopen(quiet_gate(stop_idle_chat)?);
    action()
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

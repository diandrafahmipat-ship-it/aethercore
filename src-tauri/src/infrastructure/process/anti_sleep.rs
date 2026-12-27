use std::sync::Mutex;

/// Cross-platform OS anti-sleep controller preventing host suspension while servers run 24/7.
pub struct AntiSleepController {
    inner: Mutex<AntiSleepState>,
}

struct AntiSleepState {
    active_leases: usize,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    inhibitor_child: Option<std::process::Child>,
}

impl Default for AntiSleepController {
    fn default() -> Self {
        Self::new()
    }
}

impl AntiSleepController {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(AntiSleepState {
                active_leases: 0,
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                inhibitor_child: None,
            }),
        }
    }

    pub fn acquire(&self) {
        if let Ok(mut state) = self.inner.lock() {
            state.active_leases = state.active_leases.saturating_add(1);
            if state.active_leases == 1 {
                engage_os_inhibitor(&mut state);
            }
        }
    }

    pub fn release(&self) {
        if let Ok(mut state) = self.inner.lock() {
            if state.active_leases > 0 {
                state.active_leases -= 1;
                if state.active_leases == 0 {
                    disengage_os_inhibitor(&mut state);
                }
            }
        }
    }

    pub fn is_active(&self) -> bool {
        self.inner
            .lock()
            .map(|s| s.active_leases > 0)
            .unwrap_or(false)
    }
}

impl Drop for AntiSleepController {
    fn drop(&mut self) {
        if let Ok(mut state) = self.inner.lock() {
            disengage_os_inhibitor(&mut state);
        }
    }
}

#[cfg(target_os = "linux")]
fn engage_os_inhibitor(state: &mut AntiSleepState) {
    let child = std::process::Command::new("systemd-inhibit")
        .args([
            "--what=idle:sleep",
            "--who=AetherCore",
            "--why=Running 24/7 Minecraft server",
            "--mode=block",
            "sleep",
            "infinity",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok();
    state.inhibitor_child = child;
}

#[cfg(target_os = "macos")]
fn engage_os_inhibitor(state: &mut AntiSleepState) {
    let child = std::process::Command::new("caffeinate")
        .args(["-di"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok();
    state.inhibitor_child = child;
}

#[cfg(target_os = "windows")]
fn engage_os_inhibitor(_state: &mut AntiSleepState) {
    // ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_AWAYMODE_REQUIRED
    const ES_CONTINUOUS: u32 = 0x8000_0000;
    const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
    const ES_AWAYMODE_REQUIRED: u32 = 0x0000_0040;
    unsafe extern "system" {
        fn SetThreadExecutionState(esFlags: u32) -> u32;
    }
    unsafe {
        SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_AWAYMODE_REQUIRED);
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn disengage_os_inhibitor(state: &mut AntiSleepState) {
    if let Some(mut child) = state.inhibitor_child.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(target_os = "windows")]
fn disengage_os_inhibitor(_state: &mut AntiSleepState) {
    const ES_CONTINUOUS: u32 = 0x8000_0000;
    unsafe extern "system" {
        fn SetThreadExecutionState(esFlags: u32) -> u32;
    }
    unsafe {
        SetThreadExecutionState(ES_CONTINUOUS);
    }
}

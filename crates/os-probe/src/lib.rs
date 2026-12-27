//! The native agent's foreign calls (spec 0022, resource rules): each the one way its
//! system answers, kept apart so the agent's own code stays free of `unsafe`.

#![cfg_attr(not(any(target_os = "macos", windows)), allow(unused))]

/// macOS: whether the network path is "expensive" (a phone's hotspot, cellular) or
/// "constrained" (Low Data Mode), from Network.framework's path monitor; None if it does
/// not answer within two seconds.
#[cfg(target_os = "macos")]
pub fn network_costly() -> Option<bool> {
    use std::ffi::c_void;
    use std::time::Duration;
    #[link(name = "Network", kind = "framework")]
    unsafe extern "C" {
        fn nw_path_monitor_create() -> *mut c_void;
        fn nw_path_monitor_set_queue(monitor: *mut c_void, queue: *mut c_void);
        fn nw_path_monitor_set_update_handler(
            monitor: *mut c_void,
            handler: &block2::Block<dyn Fn(*mut c_void)>,
        );
        fn nw_path_monitor_start(monitor: *mut c_void);
        fn nw_path_monitor_cancel(monitor: *mut c_void);
        fn nw_path_is_expensive(path: *mut c_void) -> bool;
        fn nw_path_is_constrained(path: *mut c_void) -> bool;
        fn nw_release(object: *mut c_void);
    }
    unsafe extern "C" {
        fn dispatch_get_global_queue(identifier: isize, flags: usize) -> *mut c_void;
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let handler = block2::RcBlock::new(move |path: *mut c_void| {
        // SAFETY: the monitor hands its current path, valid during the call.
        let costly = unsafe { nw_path_is_expensive(path) || nw_path_is_constrained(path) };
        let _ = tx.try_send(costly);
    });
    // SAFETY: the monitor is created, given a queue and a handler (which it copies),
    // started, read once, cancelled and released, in that order; the global queue is
    // never released.
    unsafe {
        let monitor = nw_path_monitor_create();
        if monitor.is_null() {
            return None;
        }
        nw_path_monitor_set_queue(monitor, dispatch_get_global_queue(0, 0));
        nw_path_monitor_set_update_handler(monitor, &handler);
        nw_path_monitor_start(monitor);
        let costly = rx.recv_timeout(Duration::from_secs(2)).ok();
        nw_path_monitor_cancel(monitor);
        nw_release(monitor);
        costly
    }
}

/// Windows: whether the shell says a full-screen program, a Direct3D full-screen program
/// or presentation mode is on (`SHQueryUserNotificationState`).
#[cfg(windows)]
pub fn screen_busy() -> Option<bool> {
    use windows_sys::Win32::UI::Shell::{
        QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
        SHQueryUserNotificationState,
    };
    let mut state = 0;
    // SAFETY: one out-parameter, written by the call.
    let hr = unsafe { SHQueryUserNotificationState(&mut state) };
    (hr >= 0).then_some(())?;
    Some(matches!(
        state,
        QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE
    ))
}

/// Windows: the sessions with a person at a screen now, at the computer itself or over
/// remote desktop: connected, and signed in. None when the system does not say.
#[cfg(windows)]
pub fn people() -> Option<Vec<u32>> {
    use windows_sys::Win32::System::RemoteDesktop::{
        WTS_CURRENT_SERVER_HANDLE, WTS_SESSION_INFOW, WTSActive, WTSEnumerateSessionsW,
        WTSFreeMemory,
    };
    let mut list: *mut WTS_SESSION_INFOW = std::ptr::null_mut();
    let mut count = 0u32;
    // SAFETY: two out-parameters, written by the call; version 1 is the only one.
    let ok =
        unsafe { WTSEnumerateSessionsW(WTS_CURRENT_SERVER_HANDLE, 0, 1, &mut list, &mut count) };
    if ok == 0 || list.is_null() {
        return None;
    }
    // SAFETY: the call succeeded, so `list` points to `count` entries, freed only below.
    let active: Vec<u32> = unsafe { std::slice::from_raw_parts(list, count as usize) }
        .iter()
        .filter(|s| s.State == WTSActive)
        .map(|s| s.SessionId)
        .collect();
    // SAFETY: allocated by WTSEnumerateSessionsW and not used after this.
    unsafe { WTSFreeMemory(list.cast()) };
    let mut signed_in = Vec::new();
    for session in active {
        // The sign-in screen is an active session without a user.
        if user_in(session)? {
            signed_in.push(session);
        }
    }
    Some(signed_in)
}

/// Whether `session` belongs to a user; None when the system does not say.
#[cfg(windows)]
fn user_in(session: u32) -> Option<bool> {
    use windows_sys::Win32::System::RemoteDesktop::{
        WTS_CURRENT_SERVER_HANDLE, WTSFreeMemory, WTSQuerySessionInformationW, WTSUserName,
    };
    let mut name: *mut u16 = std::ptr::null_mut();
    let mut bytes = 0u32;
    // SAFETY: two out-parameters, written by the call.
    let ok = unsafe {
        WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            session,
            WTSUserName,
            &mut name,
            &mut bytes,
        )
    };
    if ok == 0 || name.is_null() {
        return None;
    }
    // SAFETY: the call succeeded, so `name` is a string that ends with a zero.
    let named = unsafe { *name } != 0;
    // SAFETY: allocated by WTSQuerySessionInformationW and not used after this.
    unsafe { WTSFreeMemory(name.cast()) };
    Some(named)
}

/// Windows: shows a message and waits until it is closed.
#[cfg(windows)]
pub fn message(title: &str, text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND, MessageBoxW,
    };
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (title, text) = (wide(title), wide(text));
    // SAFETY: both strings end with a zero and outlive the call; no owner window.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND,
        );
    }
}

/// Windows: the number of the session this program runs in.
#[cfg(windows)]
pub fn this_session() -> Option<u32> {
    use windows_sys::Win32::System::{
        RemoteDesktop::ProcessIdToSessionId, Threading::GetCurrentProcessId,
    };
    let mut session = 0;
    // SAFETY: one out-parameter, written by the call; the process id is this program's.
    let ok = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) };
    (ok != 0).then_some(session)
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(target_os = "macos")]
    fn the_path_monitor_answers() {
        assert!(super::network_costly().is_some());
    }

    #[test]
    #[cfg(windows)]
    fn the_shell_answers() {
        assert!(super::screen_busy().is_some());
    }

    #[test]
    #[cfg(windows)]
    fn the_sessions_are_listed() {
        assert!(super::people().is_some());
        assert!(super::this_session().is_some());
    }
}

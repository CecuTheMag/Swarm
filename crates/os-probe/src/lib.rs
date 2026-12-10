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
}

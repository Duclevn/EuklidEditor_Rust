//! Signing out of Windows or shutting it down ends programs without closing their windows. The unsaved work is kept
//! before Windows goes on, as 1.1.1 does; other systems ask a window to close, which keeps it as well.

#[cfg(not(windows))]
pub fn watch(_window: &slint::Window) -> bool {
    true
}

/// False while the window is not made yet.
#[cfg(windows)]
pub fn watch(window: &slint::Window) -> bool {
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::{WM_ENDSESSION, WM_QUERYENDSESSION};

    unsafe extern "system" fn hears(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
        // Asked first whether it may end, and then told: what is typed in between is kept too.
        if message == WM_QUERYENDSESSION || (message == WM_ENDSESSION && w != 0) {
            crate::app::ask((), |a| a.keep_everything());
        }
        // SAFETY: the message goes on to the one who had the window before.
        unsafe { DefSubclassProc(hwnd, message, w, l) }
    }
    let Some(hwnd) = crate::taskbar::handle(window) else { return false };
    // SAFETY: the window is this thread's; the function lives as long as the program.
    unsafe { SetWindowSubclass(hwnd, Some(hears), 0x4555, 0) != 0 }
}

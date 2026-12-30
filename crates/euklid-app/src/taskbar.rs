//! The window's button on the taskbar of Windows: it blinks when a terminal out of sight rings, and shows how far a program is.
//! Other systems have no such thing.

/// State as programs report it: 0 none, 1 usual, 2 error, 3 working, 4 paused.
#[cfg(not(windows))]
pub fn show_progress(_window: &slint::Window, _state: u8, _percent: u8) {}
#[cfg(not(windows))]
pub fn blink(_window: &slint::Window) {}

#[cfg(windows)]
pub use windows::{blink, handle, show_progress};

#[cfg(windows)]
mod windows {
    use std::cell::{Cell, RefCell};
    use std::ffi::c_void;
    use windows_sys::core::{GUID, HRESULT};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows_sys::Win32::UI::WindowsAndMessaging::{FlashWindowEx, FLASHWINFO, FLASHW_TIMERNOFG, FLASHW_TRAY};

    pub fn handle(w: &slint::Window) -> Option<HWND> {
        use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use slint::winit_030::WinitWindowAccessor;
        w.with_winit_window(|w| match w.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
            _ => None,
        })?
    }

    /// The button alone, until the window comes to the front; no sound.
    pub fn blink(w: &slint::Window) {
        let Some(hwnd) = handle(w) else { return };
        let info = FLASHWINFO { cbSize: size_of::<FLASHWINFO>() as u32, hwnd, dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG, uCount: 0, dwTimeout: 0 };
        // SAFETY: the call reads one structure.
        unsafe { FlashWindowEx(&info) };
    }

    /// `ITaskbarList3`, as far as it is used.
    #[repr(C)]
    struct Table {
        query: usize,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        init: unsafe extern "system" fn(*mut c_void) -> HRESULT,
        others: [usize; 5],
        set_value: unsafe extern "system" fn(*mut c_void, HWND, u64, u64) -> HRESULT,
        set_state: unsafe extern "system" fn(*mut c_void, HWND, i32) -> HRESULT,
    }
    struct List(*mut *const Table);
    impl Drop for List {
        fn drop(&mut self) {
            // SAFETY: the object is ours.
            unsafe { ((**self.0).release)(self.0.cast()) };
        }
    }
    impl List {
        fn new() -> Option<Self> {
            const CLASS: GUID = GUID::from_u128(0x56FDF344_FD6D_11d0_958A_006097C9A090);
            const LIST3: GUID = GUID::from_u128(0xEA1AFB91_9E28_4B86_90E9_9E9F8A5EEFAF);
            let mut p: *mut c_void = std::ptr::null_mut();
            // SAFETY: on success `p` is an ITaskbarList3; its table is laid out as above.
            unsafe {
                if CoCreateInstance(&CLASS, std::ptr::null_mut(), CLSCTX_INPROC_SERVER, &LIST3, &mut p) < 0 || p.is_null() {
                    return None;
                }
                let l = List(p.cast());
                (((**l.0).init)(p) >= 0).then_some(l)
            }
        }
    }

    thread_local! {
        static LIST: RefCell<Option<List>> = const { RefCell::new(None) };
        static SHOWN: Cell<(u8, u8)> = const { Cell::new((0, 0)) };
    }

    pub fn show_progress(w: &slint::Window, state: u8, percent: u8) {
        let percent = if matches!(state, 1 | 2 | 4) { percent.min(100) } else { 0 };
        if SHOWN.get() == (state, percent) {
            return;
        }
        let Some(hwnd) = handle(w) else { return };
        LIST.with_borrow_mut(|l| {
            if l.is_none() {
                *l = List::new();
            }
            let Some(l) = l else { return };
            let flag = match state {
                1 => 2,
                2 => 4,
                3 => 1,
                4 => 8,
                _ => 0,
            };
            // SAFETY: as in `new`.
            unsafe {
                if matches!(state, 1 | 2 | 4) {
                    ((**l.0).set_value)(l.0.cast(), hwnd, percent as u64, 100);
                }
                // The window may have no button yet; then it is tried again.
                if ((**l.0).set_state)(l.0.cast(), hwnd, flag) >= 0 {
                    SHOWN.set((state, percent));
                }
            }
        });
    }
}

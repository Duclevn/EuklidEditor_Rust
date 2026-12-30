//! Which panels fit is worked out in `main.slint`; here it is held against the rules of 1.1.1 (WindowLayoutPolicy.h).

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, PlatformError, WindowAdapter};
use slint::{ComponentHandle, LogicalSize};
use std::rc::Rc;

struct Screen(Rc<MinimalSoftwareWindow>);
impl Platform for Screen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
    fn duration_since_start(&self) -> std::time::Duration {
        std::time::Duration::ZERO
    }
}

#[derive(Clone, Copy, Debug)]
struct Wish {
    width: i32,
    height: i32,
    side: bool,
    preview: bool,
    terminal: bool,
    maximized: bool,
    right: bool,
    side_last: bool,
    terminal_last: bool,
}

/// `WindowLayoutPolicy::panels` of 1.1.1: side bar, preview, terminal.
fn policy(w: Wish) -> [bool; 3] {
    if w.terminal && w.maximized {
        return [false, false, true];
    }
    let center = w.width - 44;
    let most = if w.width < 720 { w.width * 30 / 100 } else { 1 << 24 };
    let sides = if w.side_last { [0, 1] } else { [1, 0] };
    let order = if w.terminal_last { [2, sides[0], sides[1]] } else { [sides[0], sides[1], 2] };
    let mut used = 320;
    let mut shown = [false; 3];
    for kind in order {
        let (wanted, need) = match kind {
            0 => (w.side && most >= 180, 181),
            1 => (w.preview, 281),
            _ if w.right => (w.terminal && w.height >= 200, 281),
            _ => (w.terminal && w.height >= 406, 0),
        };
        if wanted && center >= used + need {
            shown[kind] = true;
            used += need;
        }
    }
    shown
}

#[test]
fn panels_give_way_as_in_1_1_1() {
    let screen = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Screen(screen.clone()))).unwrap();
    let ui = crate::MainWindow::new().unwrap();
    ui.show().unwrap();
    let m = ui.global::<crate::Model>();
    m.set_show_editor(true);
    let settle = || {
        for _ in 0..3 {
            slint::platform::update_timers_and_animations();
        }
    };
    // Title and status bar of the window.
    let (bar, status) = (ui.get_bar_height() as i32, 24);
    let mut looked = 0;
    for width in [365, 420, 499, 545, 599, 600, 644, 645, 646, 700, 719, 720, 825, 826, 926, 927, 1100, 1440] {
        for height in [199, 200, 405, 406, 700] {
            for bits in 0..128u32 {
                let on = |b: u32| bits >> b & 1 == 1;
                let w = Wish { width, height, side: on(0), preview: on(1), terminal: on(2), maximized: on(3), right: on(4), side_last: on(5), terminal_last: on(6) };
                ui.window().set_size(LogicalSize::new(width as f32, (height + bar + status) as f32));
                m.set_show_side(w.side);
                m.set_side_view(0);
                m.set_show_preview(w.preview);
                m.set_show_terminal(w.terminal);
                m.set_terminal_maximized(w.maximized);
                m.set_terminal_right(w.right);
                m.set_side_asked(w.side_last);
                m.set_terminal_asked(w.terminal_last);
                settle();
                let got = [w.side && !m.get_side_hidden(), w.preview && !m.get_preview_hidden(), w.terminal && !m.get_terminal_hidden()];
                assert_eq!(got, policy(w), "{w:?}");
                looked += 1;
            }
        }
    }
    println!("{looked} windows");
    // A search asked for in a window too narrow for a side bar takes the whole of it.
    ui.window().set_size(LogicalSize::new(500.0, 700.0));
    m.set_show_side(true);
    m.set_side_view(1);
    m.set_side_asked(true);
    m.set_terminal_asked(false);
    m.set_terminal_maximized(false);
    settle();
    assert!(m.get_search_fills() && !m.get_side_hidden());
}

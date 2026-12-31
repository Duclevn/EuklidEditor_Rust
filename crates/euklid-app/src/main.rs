#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! Euklid Editor: a code and document editor drawn by Slint, with no browser engine inside.

mod app;
mod board;
mod claude;
mod commands;
mod comparing;
mod documents;
mod explorer;
mod exporting;
mod finding;
mod icons;
mod keys;
mod palette;
#[cfg(test)]
mod panels;
mod previews;
mod run;
mod searching;
mod sessions;
mod shells;
mod settings_window;
mod sign_out;
mod single;
mod tab_strip;
mod taskbar;
mod telling;
mod terminal_tools;
mod terminals;
mod theme;
mod watching;

slint::include_modules!();

use app::{ask, with, App, Field, Place};
use slint::winit_030::WinitWindowAccessor;
use slint::ComponentHandle;
use std::path::PathBuf;

fn config_folder() -> PathBuf {
    if let Some(p) = std::env::var_os("EUKLID_CONFIG") {
        return p.into();
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    base.unwrap_or_default().join("Euklid Editor")
}

const USAGE: &str = "Euklid Editor

Usage: euklid-editor [options] [files or a folder]

A file may end in :line or :line:column. The files open in the window that is
already there for the profile, if there is one.
  --profile NAME  Use settings and tabs of their own (letters, digits, _ and -)
  --new-window    Open another window; its tabs are not remembered
  --wait          Return when the tabs of the files are closed
  --help          Show this text
  --version       Show the version
";

#[derive(Default)]
struct Arguments {
    profile: String,
    new_window: bool,
    wait: bool,
    names: Vec<String>,
}

fn arguments() -> Arguments {
    let mut a = Arguments::default();
    let mut list = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned());
    let fail = |text: &str| -> ! {
        eprintln!("{text}\n\n{USAGE}");
        std::process::exit(2)
    };
    while let Some(s) = list.next() {
        match s.as_str() {
            "--help" | "-h" => {
                print!("{USAGE}");
                std::process::exit(0)
            }
            "--version" | "-V" => {
                println!("Euklid Editor {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0)
            }
            "--new-window" => a.new_window = true,
            "--wait" => a.wait = true,
            "--profile" => a.profile = list.next().unwrap_or_else(|| fail("--profile needs a name.")),
            "--" => a.names.extend(list.by_ref()),
            s if s.starts_with("--profile=") => a.profile = s["--profile=".len()..].into(),
            s if s.starts_with("--") => fail(&format!("{s} is not an option.")),
            _ => a.names.push(s),
        }
    }
    let fits = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    if a.profile.len() > 64 || !a.profile.chars().all(fits) {
        fail("A profile's name has letters, digits, _ and -, at most 64.");
    }
    a
}

/// A fault leaves a trace to send with a report: where it happened, never what was in a document.
fn note_faults(config: &std::path::Path) {
    let file = config.join("crash.log");
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        use std::io::Write;
        usual(p);
        let place = p.location().map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column())).unwrap_or_default();
        let thread = std::thread::current().name().unwrap_or("a worker").to_owned();
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        // The last faults are enough.
        let long = std::fs::metadata(&file).is_ok_and(|m| m.len() > 64 * 1024);
        let _ = std::fs::OpenOptions::new().create(true).write(true).append(!long).truncate(long).open(&file).and_then(|mut f| {
            writeln!(f, "{time} version {} {} thread {thread}: {place}", env!("CARGO_PKG_VERSION"), std::env::consts::OS)
        });
    }));
}

/// A program with a window has no console on Windows; `--help` and the like use the one it was started from.
fn borrow_console() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
        // SAFETY: no memory is passed; failing leaves everything as it was.
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
}

fn main() {
    app::log("start");
    borrow_console();
    let arguments = arguments();
    let mut config = config_folder();
    if !arguments.profile.is_empty() {
        config = config.join("Profiles").join(&arguments.profile);
    }
    note_faults(&config);
    let folder = std::env::current_dir().unwrap_or_default();
    let targets = single::targets(&arguments.names, &folder);
    let lock = match single::start(&config, &targets, arguments.wait && !targets.is_empty(), arguments.new_window) {
        Ok(single::Start::Handed) => return,
        Ok(single::Start::First(lock)) => Some(lock),
        Ok(single::Start::Beside) => None,
        Ok(single::Start::Refused) => std::process::exit(4),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(3)
        }
    };
    if lock.is_some() {
        single::listen(&config);
    }
    let ui = MainWindow::new().expect("the window could not be made");
    euklid_paint::signs_have_a_font!(slint::fontique_012::fontique, &mut slint::fontique_012::shared_collection());
    wire(&ui);
    let mut app = App::new(ui.clone_strong(), config);
    app.beside = lock.is_none();
    app.profile = arguments.profile;
    let s = app.settings.clone();
    if let [_, _, w, h] = s.window_bounds[..] {
        ui.window().set_size(slint::LogicalSize::new(w.max(480.0) as f32, h.max(320.0) as f32));
    }
    let (folders, files): (Vec<_>, Vec<_>) = targets.into_iter().partition(|t| t.path.is_dir());
    let folder = folders.into_iter().next_back().map(|t| t.path);
    let folder = folder.or_else(|| Some(PathBuf::from(&s.workspace_path)).filter(|p| p.is_dir()));
    if let Some(f) = folder {
        app.open_folder(f);
        app.model().set_show_side(s.explorer_visible);
    }
    app.recent_rows();
    app.restore_search_fields();
    app.restore_session();
    let targeted = !files.is_empty();
    app.open_targets(files);
    app::install(app);
    let watched = std::cell::Cell::new(false);
    ui.window().on_winit_window_event(move |w, e| {
        if !watched.get() {
            watched.set(sign_out::watch(w));
        }
        let e = e.clone();
        // The key's own event comes right after this one, so it must be seen now.
        ask((), |a| a.on_winit(&e));
        if matches!(&e, slint::winit_030::winit::event::WindowEvent::KeyboardInput { event, .. } if event.state.is_pressed()) {
            use i_slint_core::properties::ChangeTracker;
            if ask(false, |a| a.hear_the_keys()) {
                ChangeTracker::run_change_handlers();
                if ask(false, |a| !a.keys_are_heard()) {
                    ask((), |a| a.focus(Place::Window));
                    ChangeTracker::run_change_handlers();
                }
            }
        }
        slint::winit_030::EventResult::Propagate
    });
    ui.window().on_close_requested(|| {
        with(|a| a.request_close());
        // The window goes when the answer is known.
        slint::CloseRequestResponse::KeepWindowShown
    });
    slint::Timer::single_shot(std::time::Duration::ZERO, move || {
        with(move |a| {
            a.make_titles();
            if s.window_maximized {
                a.toggle_maximize();
            }
            if s.terminal_visible {
                a.show_terminal(true);
                if s.terminal_maximized && !targeted {
                    a.model().set_terminal_maximized(true);
                } else {
                    a.focus_editor();
                }
            }
            if a.groups[0].tabs.is_empty() {
                a.focus(Place::Editor(0));
            }
        })
    });
    ui.show().expect("the window could not be shown");
    app::log("shown");
    slint::run_event_loop_until_quit().expect("the event loop failed");
    // Shells end with the window.
    app::log("event loop over");
    drop(app::remove());
    app::log("app dropped");
    // Programs in the terminals are asked to end and have a moment for it.
    euklid_term::wait_for_closed(std::time::Duration::from_secs(5));
    app::log("shells closed");
    // Everything is saved and the shells are gone. Taking the caches and the window system apart
    // piece by piece would only keep the process around for another second.
    std::process::exit(0);
}

fn wire(ui: &MainWindow) {
    use slint::private_unstable_api::re_exports::EventResult;
    let m = ui.global::<Model>();
    let used = |b: bool| if b { EventResult::Accept } else { EventResult::Reject };
    m.on_menu_title(|i, p| with(move |a| a.menu_title(i as usize, p)));
    m.on_menu_hover(|l, i| with(move |a| a.menu_hover(l as usize, i as usize)));
    m.on_menu_pick(|l, i| with(move |a| a.menu_pick(l as usize, i as usize)));
    m.on_menu_close(|| with(|a| a.close_menu()));
    m.on_command(|id| with(move |a| a.run(&id)));
    m.on_drag(|| with(|a| a.drag_window()));
    m.on_minimize(|| with(|a| a.ui.window().set_minimized(true)));
    m.on_toggle_maximize(|| with(|a| a.toggle_maximize()));
    m.on_close(|| with(|a| a.request_close()));

    m.on_tree_click(|i, k, m| with(move |a| a.tree_click(i as usize, k, m)));
    m.on_tree_menu(|i, x, y| with(move |a| a.tree_menu(i, x, y)));
    m.on_tree_drag(|from, to, done| with(move |a| a.tree_drag(from as usize, to, done)));
    m.on_window_key(move |e| used(ask(false, |a| a.key(Place::Window, &e))));
    m.on_window_focus(|on| with(move |a| a.focus_changed(Place::Window, on)));
    m.on_tree_focus(|on| with(move |a| a.focus_changed(Place::Tree, on)));
    m.on_tree_key(move |e| used(ask(false, |a| a.key(Place::Tree, &e))));
    m.on_tree_commit(|t, ok, back| with(move |a| a.tree_commit(&t, ok, back)));

    m.on_tab_click(|g, i, b, x, y| {
        with(move |a| {
            let (g, i) = (g as usize, i as usize);
            match b {
                0 => a.show_tab(g, i),
                1 => a.close_tab(g, i),
                2 => {
                    a.show_tab(g, i);
                    a.tab_menu(x, y);
                }
                _ => {}
            }
        })
    });
    m.on_tab_close(|g, i| with(move |a| a.close_tab(g as usize, i as usize)));
    m.on_tab_scroll(|g, right, at, room| crate::app::ask(at, move |a| a.scroll_tabs(g as usize, right, at, room)));
    m.on_tab_wheel(|g, back| with(move |a| a.wheel_tabs(g as usize, back)));
    m.on_tab_move(|g, i, to| with(move |a| a.move_tab(g as usize, i as usize, to as usize)));
    m.on_editor_pointer(|g, k, b, x, y, m| with(move |a| a.editor_pointer(g as usize, k, b, x, y, m)));
    m.on_editor_wheel(|g, x, y, m| with(move |a| a.editor_wheel(g as usize, x, y, m)));
    m.on_editor_size(|g, w, h| with(move |a| a.editor_resized(g as usize, w, h)));
    m.on_editor_left(|g| with(move |a| a.editor_left(g as usize)));
    m.on_editor_key(move |g, e| used(ask(false, |a| a.key(Place::Editor(g as usize), &e))));
    m.on_editor_typed(|g, t| with(move |a| a.editor_typed(g as usize, &t)));
    m.on_editor_composing(|g, t| with(move |a| a.editor_composing(g as usize, &t)));
    m.on_editor_focus(|g, on| with(move |a| a.focus_changed(Place::Editor(g as usize), on)));
    m.on_editor_scroll(|g, across, v| with(move |a| a.editor_scroll(g as usize, across, v)));
    m.on_notice_action(|g, i| with(move |a| a.notice_action(g as usize, i == 1)));

    m.on_contents_toggle(|p| with(move |a| a.contents_toggle(p as usize)));
    m.on_contents_pick(|i| with(move |a| a.contents_pick(i as usize)));
    m.on_preview_key(move |e| used(ask(false, |a| a.key(Place::Preview, &e))));
    m.on_preview_pointer(|k, b, x, y, m| {
        with(move |a| {
            a.hold_keys(0, m);
            let pointer = a.preview_pointer(0, Place::Preview, k, b, x, y);
            a.model().set_preview_pointer_kind(pointer);
        })
    });
    m.on_preview_wheel(|dx, dy, m| with(move |a| a.preview_wheel(0, dx, dy, m)));
    m.on_preview_size(|w, h| with(move |a| a.preview_resized(w, h)));
    m.on_preview_scroll(|across, v| with(move |a| a.preview_scrolled(0, across, v)));
    m.on_stage_action(|p, what| with(move |a| a.stage_action(p as usize, what)));
    m.on_preview_left(|| with(|a| a.preview_left(0)));
    m.on_data_action(|p, what| with(move |a| a.data_action(p as usize, what)));
    m.on_data_filter(|p, t| with(move |a| a.data_filter(p as usize, &t)));
    m.on_preview_focus(|on| with(move |a| a.focus_changed(Place::Preview, on)));

    m.on_terminal_rename(|t, keep, back| with(move |a| a.name_terminal(&t, keep, back)));
    m.on_terminal_tab(|i, b, x, y| {
        with(move |a| {
            let i = i as usize;
            match b {
                1 => a.close_terminal(i),
                2 => {
                    a.select_terminal(i);
                    a.terminal_menu(x, y);
                }
                3 => a.run("terminal.renameTab"),
                _ => a.select_terminal(i),
            }
        })
    });
    m.on_terminal_tab_close(|i| with(move |a| a.close_terminal(i as usize)));
    m.on_terminal_pointer(|k, b, x, y, m| with(move |a| a.terminal_pointer(k, b, x, y, m)));
    m.on_terminal_offer_answer(|open| with(move |a| a.answer_offer(open)));
    m.on_terminal_left(|| with(|a| a.terminal_left()));
    m.on_terminal_wheel(|_, y, m| with(move |a| a.terminal_wheel(y, 0.0, 0.0, m)));
    m.on_terminal_size(|w, h| with(move |a| a.terminal_resized(w, h)));
    m.on_terminal_key(move |e| used(ask(false, |a| a.key(Place::Terminal, &e))));
    m.on_terminal_typed(|t| with(move |a| a.terminal_typed(&t)));
    m.on_terminal_composing(|t| with(move |a| a.terminal_composing(&t)));
    m.on_terminal_focus(|on| with(move |a| a.focus_changed(Place::Terminal, on)));
    m.on_terminal_scrolled(|v| with(move |a| a.terminal_scrolled(v)));
    m.on_terminal_more(|x, y| with(move |a| a.terminal_more(x, y)));
    m.on_terminal_profiles(|x, y| with(move |a| a.terminal_profiles(x, y)));

    m.on_status_click(|id, _, _| with(move |a| a.status_click(&id)));
    m.on_find_edited(|| with(|a| a.find_again(true)));
    m.on_find_toggle(|i| with(move |a| a.find_toggle(i)));
    m.on_find_action(|w| with(move |a| a.find_action(&w)));
    m.on_find_key(move |replace, e| used(ask(false, |a| a.key(Place::Field(Field::Find { replace }), &e))));

    m.on_search_edited(|| with(|a| a.search_edited()));
    m.on_search_replace_edited(|| with(|a| a.search_replace_edited()));
    m.on_search_toggle(|i| with(move |a| a.search_toggle(i)));
    m.on_search_click(|i, k| with(move |a| a.search_click(i, k)));
    ui.global::<Fit>().on_cut(|text, room, size, middle| crate::tab_strip::cut(&text, room, size, middle).into());
    m.on_search_before(|a, b, c, w| crate::searching::before(&a, &b, &c, w).into());
    m.on_search_replace_all(|| with(|a| a.search_replace_all()));
    m.on_search_key(move |e| used(ask(false, |a| a.key(Place::Field(Field::Search), &e))));

    m.on_palette_edited(|t| with(move |a| a.palette_edited(&t)));
    m.on_palette_key(move |e| used(ask(false, |a| a.key(Place::Field(Field::Palette), &e))));
    m.on_palette_pick(|i| with(move |a| a.palette_pick(i as usize)));
    m.on_palette_close(|| with(|a| a.close_palette()));
    m.on_dialog_link(|i| with(move |a| a.dialog_link(i as usize)));
    m.on_dialog_answer(|i| with(move |a| a.answer_dialog(usize::try_from(i).ok())));
    m.on_dialog_key(move |e| used(ask(false, |a| a.key(Place::Field(Field::Dialog), &e))));
    m.on_compare_size(|s, w, h| with(move |a| a.compare_size(s as usize, w, h)));
    m.on_compare_pointer(|s, k, b, x, y, m| with(move |a| a.compare_pointer(s as usize, k, b, x, y, m)));
    m.on_compare_wheel(|x, y, m| with(move |a| a.compare_wheel(x, y, m)));
    m.on_compare_scroll(|across, v| with(move |a| a.compare_scroll(across, v)));
    m.on_compare_key(move |s, e| used(ask(false, |a| a.key(Place::Compare(s as usize), &e))));
    m.on_compare_focus(|s, on| with(move |a| a.focus_changed(Place::Compare(s as usize), on)));
    m.on_compare_act(|what| with(move |a| match what {
        0 => a.close_compare(),
        1 => a.go_to_difference(true),
        2 => a.go_to_difference(false),
        3 => a.compare_option(),
        _ => a.decide_review(what == 4),
    }));
    m.on_settings_show(|i| with(move |a| a.settings_page(i as usize)));
    m.on_settings_edit(|id, t| with(move |a| a.settings_edit(&id, &t)));
    m.on_settings_step(|id, by| with(move |a| a.settings_step(&id, by)));
    m.on_settings_choose(|id, x, y| with(move |a| a.settings_choose(&id, x, y)));
    m.on_settings_done(|how| with(move |a| a.settings_done(how)));
    m.on_settings_key(move |e| used(ask(false, |a| a.key(Place::Field(Field::Settings), &e))));
    m.on_recent(|folder, i| {
        with(move |a| {
            let list = if folder { &a.settings.recent_folders } else { &a.settings.recent_files };
            if let Some(p) = list.get(i as usize).cloned() {
                a.open_recent(&p, folder);
            }
        })
    });
}

use crate::*;
use alacritty_terminal::index::Line;
use euklid_paint::Canvas;
use std::rc::Rc;
use std::time::{Duration, Instant};

fn term() -> Terminal {
    let mut t = Terminal::new(Appearance::default(), Rc::new(TermTheme::default()));
    t.resize(800, 500, 1.0);
    t
}

#[test]
fn feeds_and_marks() {
    let mut t = term();
    let mut n = vec![];
    t.feed(b"\x1b]0;hi\x07\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07a.txt\r\nb.txt\r\n\x1b]133;D;2\x07\x1b]133;A\x07$ ", &mut n);
    assert_eq!(n, [Notice::Title("hi".into()), Notice::CommandEnded(Some(2))].into_iter().rev().collect::<Vec<_>>());
    assert_eq!(t.last_output().unwrap(), "a.txt\nb.txt");
    assert_eq!(t.marks.len(), 2);
    assert_eq!(t.marks[0].kind, MarkKind::Failure);
}

#[test]
fn marks_survive_scrolling_and_wrapping() {
    marks_survive(true);
    marks_survive(false);
}
/// `pulls`: as with the shells of Linux, or as with a console host.
fn marks_survive(pulls: bool) {
    let mut t = Terminal::new(Appearance { scrollback: 1000, ..Default::default() }, Rc::new(TermTheme::default()));
    t.term.pulls_history = pulls;
    t.resize(800, 500, 1.0);
    let mut n = vec![];
    for i in 0..20_000 {
        if i % 1000 == 0 {
            t.feed(format!("\x1b]133;A\x07prompt {i}\r\n").as_bytes(), &mut n);
        }
        t.feed(format!("line {i} {}\r\n", "x".repeat(120)).as_bytes(), &mut n);
    }
    assert!(t.scroll_state().0 <= 1000 + 4096);
    let check = |t: &mut Terminal| {
        let m = t.marks.last().copied().unwrap();
        let l = t.line_of(m.line);
        let text = t.line_at(alacritty_terminal::index::Point::new(l, alacritty_terminal::index::Column(0))).text;
        assert!(text.starts_with("prompt "), "{text}");
    };
    if !t.marks.is_empty() {
        check(&mut t);
    }
    t.feed(b"\x1b]133;A\x07prompt last\r\nwrapped ", &mut n);
    t.resize(400, 500, 1.0);
    check(&mut t);
    t.resize(1200, 300, 1.0);
    check(&mut t);
    // Also while a program with a screen of its own runs.
    t.feed(b"\x1b[?1049h", &mut n);
    for (w, h) in [(500, 200), (300, 600), (900, 400)] {
        t.resize(w, h, 1.0);
    }
    t.feed(b"\x1b[?1049l", &mut n);
    check(&mut t);
    // Every prompt that is still there keeps its line, whatever the sizes in between.
    t.feed(b"\r\n", &mut n);
    for (i, w) in [330, 1100, 260, 800, 640].into_iter().enumerate() {
        for k in 0..40 {
            t.feed(format!("\x1b]133;A\x07prompt {i} {k}\r\n{}\r\n", "long ".repeat(k)).as_bytes(), &mut n);
        }
        t.resize(w, 200 + 90 * i as u32, 1.0);
        for m in t.marks.clone() {
            let text = t.line_at(alacritty_terminal::index::Point::new(t.line_of(m.line), alacritty_terminal::index::Column(0))).text;
            assert!(text.starts_with("prompt "), "{pulls} {i}: {text}");
        }
    }
}

#[test]
fn finds_and_selects() {
    let mut t = term();
    t.feed("Đây là file main.rs và Main.RS\r\n".as_bytes(), &mut vec![]);
    assert_eq!(t.find("main.rs", false, false, false), Some(2));
    t.select_all();
    assert_eq!(t.selection().unwrap().trim_end(), "Đây là file main.rs và Main.RS");
    assert!(t.guard("a\nb").is_some() && t.guard("a\n").is_none());
}

#[test]
fn boxes_have_no_gaps() {
    let mut t = term();
    t.feed("┌──┐\r\n│▓▓│\r\n╰──╯ ═╬═ ▀▄ ".as_bytes(), &mut vec![]);
    let mut px = vec![0; 800 * 500 * 4];
    t.paint(&mut Canvas::new(&mut px, 800, 500));
    // Along the top edge of the box every pixel from the first middle to the last is drawn.
    let (w, h) = (t.cell_w as usize, t.cell_h as usize);
    let y = 4 + h / 2;
    let row = (0..h).map(|d| y - h / 2 + d).max_by_key(|&y| (8..8 + 4 * w).filter(|&x| px[(y * 800 + x) * 4] > 100).count()).unwrap();
    let ink: Vec<usize> = (8..8 + 4 * w).filter(|&x| px[(row * 800 + x) * 4] > 100).collect();
    assert_eq!(ink.len(), ink.last().unwrap() - ink[0] + 1);
    assert!(ink.len() >= 3 * w - 1);
}

#[track_caller]
fn run(t: &mut Terminal, until: impl Fn(&Terminal, &[Notice]) -> bool) -> Vec<Notice> {
    let mut n = vec![];
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        t.process(Duration::from_millis(5), &mut n);
        if until(t, &n) {
            return n;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out: {:?}\n{}", n, t.all_text());
}

fn fed(text: &str) -> Terminal {
    let mut t = term();
    t.feed(text.as_bytes(), &mut vec![]);
    t
}

/// The rules of 1.1.1 for a paste: what counts as a line, what is cut, what is asked about.
#[test]
fn pasting() {
    use crate::terminal::pasted_lines;
    for (text, n) in [("", 0), ("a", 1), ("a\n", 1), ("a\r\n\r\n", 1), ("a\nb", 2), ("a\r\nb", 2), ("a\rb", 2), ("a\n\nb\n", 3), ("\n", 0), ("a\r\r\nb", 3)] {
        assert_eq!(pasted_lines(text), n, "{text:?}");
    }
    assert_eq!(Terminal::trimmed_paste("npm run build \t\r\n"), "npm run build");
    assert_eq!(Terminal::trimmed_paste("a\nb\n"), "a\nb\n");
    let t = term();
    assert_eq!(t.guard("one line"), None);
    // A lone carriage return runs a line as well.
    assert_eq!(t.guard("curl x\rrm -rf y"), Some((2, 15)));
    assert_eq!(t.guard(&"đ".repeat(3000)), Some((1, 6000)));
    for on in ["\x1b[?2004h", "\x1b[?1049h"] {
        assert_eq!(fed(on).guard("a\nb"), None);
    }
    let mut t = term();
    t.set_appearance(Appearance { paste_guard: false, ..Default::default() });
    assert_eq!(t.guard("a\nb"), None);
}

/// What a program leaves behind does not reach the next shell.
#[test]
fn a_program_that_ended_leaves_nothing() {
    let mut t = fed("before\r\n\x1b[?1049h\x1b[?1003h\x1b[?1006h\x1b[?2004h\x1b[?1h\x1b[?25l\x1b[3;5r\x1b[?9001h\x1b[31mscreen\x1b[?2026hhalf");
    assert!(t.full_screen_program());
    t.say_ended("[process stopped] Press Enter to restart");
    assert!(!t.full_screen_program() && !t.wants_mouse());
    assert_eq!(t.screen_text(), "before\n\n[process stopped] Press Enter to restart");
    assert_eq!(t.guard("a\nb"), Some((2, 3)));
    // The whole screen scrolls again.
    t.feed("x\r\n".repeat(60).as_bytes(), &mut vec![]);
    assert!(t.all_text().starts_with("before") && t.scroll_state().0 > 30);
    let rows = t.columns_rows().1;
    t.fresh_screen();
    assert_eq!(t.screen_text(), "");
    assert!(t.all_text().contains("before") && t.scroll_state().0 > rows);
    t.feed(b"$ ", &mut vec![]);
    assert_eq!(t.screen_text(), "$");
}

#[test]
fn clearing_keeps_the_line_of_the_cursor() {
    let mut t = fed(&format!("{}$ half a comm\x1b[3D", "line\r\n".repeat(200)));
    t.clear();
    assert_eq!((t.all_text().as_str(), t.scroll_state()), ("$ half a comm", (0, 0)));
    t.feed(b"XYZ\r\nnext", &mut vec![]);
    assert_eq!(t.all_text(), "$ half a cXYZ\nnext");
    // On the first row, and what stands below goes too.
    let mut t = fed("one\r\ntwo\r\nthree\x1b[H");
    t.clear();
    assert_eq!(t.all_text(), "one");
    let mut t = fed("\x1b[?1049hfull screen");
    t.clear();
    assert_eq!(t.screen_text(), "full screen");
}

/// How far the cursor goes for emoji of several characters: what Windows' newer console and 1.1.1 count.
#[test]
fn emoji_of_several_characters() {
    let far = |s: &str| fed(s).term.grid().cursor.point.column.0;
    for (s, n) in [
        ("a", 1), ("ề", 1), ("e\u{302}\u{300}", 1), ("漢", 2), ("👍", 2), ("👍🏽", 2), ("👩\u{200d}💻", 2), ("👨\u{200d}👩\u{200d}👧\u{200d}👦", 2), ("⚠\u{fe0f}", 2), ("❤\u{fe0f}", 2), ("⚠", 1),
        ("🇻🇳", 2), ("✅", 2), ("1\u{fe0f}\u{20e3}", 2), ("หนังสือ", 5), ("हिन्दी", 2), ("한국", 4), ("각", 2), ("🇻🇳🇻🇳", 4), ("🇻", 1), ("👩🏽\u{200d}🚀x", 3), ("🏽", 2), ("a🏽", 2), ("\u{200d}💻", 2), ("⚠\u{fe0f}⚠\u{fe0f}!", 5),
    ] {
        assert_eq!(far(s), n, "{s}");
    }
    assert_eq!(fed("x👩\u{200d}💻⚠\u{fe0f}y").screen_text(), "x👩\u{200d}💻⚠\u{fe0f}y");
    // At the end of a row, and over it.
    let mut t = term();
    let (columns, _) = t.columns_rows();
    t.feed(format!("{}⚠\u{fe0f}b", "a".repeat(columns - 1)).as_bytes(), &mut vec![]);
    assert_eq!(t.term.grid().cursor.point.line.0, 1);
    let mut t = term();
    t.feed(format!("{}👍🏽b", "a".repeat(columns - 2)).as_bytes(), &mut vec![]);
    assert_eq!((t.term.grid().cursor.point.line.0, t.term.grid().cursor.point.column.0), (1, 1));
}

/// 80 columns and 25 rows, whatever the font measures.
fn vt() -> Terminal {
    let mut t = term();
    for w in 300..1400 {
        t.resize(w, 700, 1.0);
        if t.columns_rows().0 == 80 {
            break;
        }
    }
    for h in 200..1000 {
        t.resize(t.width, h, 1.0);
        if t.columns_rows() == (80, 25) {
            return t;
        }
    }
    panic!("no size has 80 columns and 25 rows");
}

/// The recordings that xterm.js is tested with, and the screen each leaves (tests-data/xterm, its own license beside them).
#[test]
fn the_recordings_of_xterm() {
    // What xterm.js itself does not compare, and why this terminal differs.
    const OTHER: &[(&str, &str)] = &[
        ("t0055-EL", "xterm.js leaves it out"),
        ("t0084-CBT", "xterm.js leaves it out"),
        ("t0101-NLM", "xterm.js leaves it out"),
        ("t0103-reverse_wrap", "xterm.js leaves it out"),
        ("t0504-vim", "xterm.js leaves it out"),
        ("t600-DECSTBM_SR", "scrolling to the side is not known here"),
        ("t601-DECSTBM_SL", "scrolling to the side is not known here"),
        ("t602-DECSTBM_DECIC", "columns are not inserted"),
        ("t603-DECSTBM_DECDC", "columns are not deleted"),
    ];
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests-data/xterm");
    let mut wrong = vec![];
    let mut n = 0;
    for f in std::fs::read_dir(folder).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "in")) {
        let name = f.file_stem().unwrap().to_string_lossy().into_owned();
        if OTHER.iter().any(|o| o.0 == name) {
            continue;
        }
        n += 1;
        // As through a pseudo-terminal: a line feed becomes CR LF.
        let text = String::from_utf8_lossy(&std::fs::read(&f).unwrap()).replace('\n', "\r\n");
        let mut t = vt();
        // A console host leaves out margins that end below the screen, which xterm.js does not.
        t.term.pulls_history = true;
        t.feed(text.as_bytes(), &mut vec![]);
        let g = t.term.grid();
        let got: Vec<String> = (0..25).map(|l| t.text_between(Line(l), Line(l)).trim_end().to_owned()).collect();
        let _ = g;
        let want = std::fs::read_to_string(f.with_extension("text")).unwrap();
        let want: Vec<String> = want.split('\n').take(25).map(|l| l.trim_end().to_owned()).collect();
        if got != want {
            let at = (0..25).find(|&i| got.get(i) != want.get(i)).unwrap();
            wrong.push(format!("{name} row {}:\n  is     {:?}\n  should {:?}", at + 1, got.get(at), want.get(at)));
        }
    }
    assert!(n > 60 && wrong.is_empty(), "{} of {n} differ\n{}", wrong.len(), wrong.join("\n"));
}

/// Bytes without sense, and sequences with sense in no order, between resizes and what the window asks for: nothing breaks,
/// nothing hangs, and what the terminal keeps has a bound.
#[test]
fn nonsense() {
    const PIECES: &[&str] = &[
        "\x1b[", "\x1b]", "\x1bP", "\x1b_", "\x1b\\", "\x07", ";", "?", ">", "0", "1", "7", "9", "25", "80", "47", "1049", "2026", "99999999999", "h", "l", "m", "H", "A", "B", "J", "K", "L", "M", "P",
        "@", "X", "r", "S", "T", "b", "n", "c", "u", "q", "\x1b[!p", "\x1bc", "\x1b7", "\x1b8", "\x1b[?1049h", "\x1b[?1049l", "\x1b[?6h", "\x1b[3;9r", "\x1b[2J", "\x1b[3J", "\x1b]133;A\x07",
        "\x1b]133;D;1\x07", "\x1b]8;;http://x/\x07", "\x1b]52;c;aGk=\x07", "\x1b]0;t\x07", "\r\n", "\n", "\r", "\t", "\x08", "abc", "ề", "e\u{302}\u{300}", "漢", "👩\u{200d}💻", "⚠\u{fe0f}", "\u{200d}",
        "🏽", "\u{fe0f}", "🇻", "\x1b(0", "\x0e", "\x0f", "\x18", "\u{9b}", "\x1b[>1u", "\x1b[<u", "\x1b[?u", "\x1b[4h", "\x1b[g", "\x1bH", "\x1b[38;2;1;2;3m", "\x1b[38:5:3m", "\x1b#8",
    ];
    // `EUKLID_SEED` and `EUKLID_SECONDS` for longer rounds by hand.
    let given = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
    let mut seed = 0x2545_f491_4f6c_dd1du64 ^ given("EUKLID_SEED").unwrap_or(0).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let seconds = given("EUKLID_SECONDS").unwrap_or(3);
    let mut next = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let start = Instant::now();
    let mut rounds = 0;
    while start.elapsed() < Duration::from_secs(seconds) {
        rounds += 1;
        let mut t = Terminal::new(Appearance { scrollback: 200, ..Default::default() }, Rc::new(TermTheme::default()));
        t.resize(100 + next(700) as u32, 30 + next(500) as u32, 1.0);
        let mut n = vec![];
        for _ in 0..300 {
            let mut b = vec![];
            for _ in 0..next(12) {
                match next(8) {
                    0 => b.push(next(256) as u8),
                    _ => b.extend_from_slice(PIECES[next(PIECES.len())].as_bytes()),
                }
            }
            t.feed(&b, &mut n);
            match next(24) {
                0 => t.resize(1 + next(900) as u32, 1 + next(600) as u32, [1.0, 1.25, 1.5, 2.0][next(4)]),
                1 => t.clear(),
                2 => t.fresh_screen(),
                3 => t.say_ended("ended"),
                4 => {
                    t.find("a.*c", false, false, true);
                    t.find_next(next(2) == 0);
                }
                5 => {
                    t.mouse_down(next(900) as f32, next(600) as f32, 0, 1 + next(3) as u32, Mods::default());
                    t.mouse_move(next(900) as f32, next(600) as f32, Mods::default());
                    t.mouse_up(next(900) as f32, next(600) as f32, 0, Mods::default());
                    t.selection();
                }
                6 => t.scroll_to_offset(next(400)),
                7 => drop(t.walk_marks(next(2) == 0)),
                8 => drop((t.all_text(), t.last_output(), t.at_empty_prompt(), t.cursor_line())),
                9 => drop(t.output_lines(5000)),
                10 => {
                    let mut b = vec![0; (t.width * t.height * 4) as usize];
                    t.paint(&mut Canvas::new(&mut b, t.width, t.height));
                }
                11 => drop(t.hyperlink_at(t.cell_at(next(900) as f32, next(600) as f32).0)),
                _ => {}
            }
        }
        assert!(t.scroll_state().0 < 200 + 4096 * 2 + 600 && t.marks.len() <= 4000);
        // It still works.
        t.resize(500, 300, 1.0);
        t.say_ended("");
        t.feed(b"\x1b[?2026l\x1bc", &mut n);
        t.feed("vẫn chạy".as_bytes(), &mut n);
        assert_eq!(t.screen_text(), "vẫn chạy");
    }
    println!("{rounds} rounds");
}

#[test]
fn titles_are_one_plain_line() {
    let mut n = vec![];
    term().feed("\x1b]0;  a\u{202e}b\x07\x1b]2;x\u{2066}y\u{9b}z\x1b\\".as_bytes(), &mut n);
    assert_eq!(n, [Notice::Title("ab".into()), Notice::Title("xyz".into())]);
}

#[cfg(unix)]
fn sh(script: &str) -> ShellCommand {
    ShellCommand { program: "/bin/sh".into(), arguments: vec!["-c".into(), script.into()], ..Default::default() }
}
#[cfg(unix)]
fn bash() -> ShellCommand {
    ShellCommand { program: "/bin/bash".into(), arguments: vec!["--norc".into(), "--noprofile".into()], environment: vec![("PS1".into(), "$ ".into())], ..Default::default() }
}
#[cfg(unix)]
fn alive(id: i32) -> bool {
    // A zombie waits for whoever started it and runs no more.
    unsafe { libc::kill(id, 0) == 0 && !std::fs::read_to_string(format!("/proc/{id}/stat")).unwrap_or_default().contains(") Z ") }
}

/// Closing a terminal ends what was started in it: in the background, deaf to the hang-up, stopped, or by a shell that is gone.
#[cfg(unix)]
#[test]
fn nothing_is_left_running() {
    let mut t = term();
    t.start(&bash(), || {}).unwrap();
    run(&mut t, |t, _| t.screen_text().contains('$'));
    t.text("sleep 1001 & nohup sleep 1002 >/dev/null 2>&1 & (trap '' HUP TERM; sleep 1003; sleep 1003) & sleep 1004 & kill -STOP $!; (sleep 1005 &); clear; jobs -p; echo ready\r");
    run(&mut t, |t, _| t.screen_text().lines().any(|l| l.trim() == "ready"));
    let shell = t.process_id().unwrap() as i32;
    let of_session = || {
        let all = std::fs::read_dir("/proc").unwrap().flatten().filter_map(|e| e.file_name().to_str()?.parse::<i32>().ok());
        all.filter(|&id| alive(id) && unsafe { libc::getsid(id) } == shell).collect::<Vec<_>>()
    };
    if cfg!(target_os = "linux") {
        assert!(of_session().len() >= 7, "{:?}", of_session());
    }
    let start = Instant::now();
    t.stop();
    wait_for_closed(Duration::from_secs(5));
    assert!(start.elapsed() < Duration::from_secs(2));
    if cfg!(target_os = "linux") {
        assert_eq!(of_session(), Vec::<i32>::new());
    }
    assert!(!alive(shell));
}

/// A shell that ends by itself takes its background programs along, and says how it ended.
#[cfg(unix)]
#[test]
fn how_a_shell_ends() {
    for (script, code) in [("exit 0", 0), ("exit 7", 7), ("kill -9 $$", 137), ("kill -SEGV $$", 139), ("sleep 1006 & exit 4", 4)] {
        let mut t = term();
        t.start(&sh(script), || {}).unwrap();
        run(&mut t, |_, n| n.contains(&Notice::Exit(code)));
        assert!(!t.is_running() && !t.has_running_command());
    }
    let mut t = term();
    let e = t.start(&ShellCommand { program: "/no/such/shell".into(), ..Default::default() }, || {}).unwrap_err();
    assert!(e.contains("/no/such/shell"), "{e}");
}

/// Closing while the program writes as fast as it can, and many terminals one after the other: no wait, no file left open.
#[cfg(unix)]
#[test]
fn closing_in_full_flight() {
    for i in 0..12 {
        let mut t = term();
        t.start(&sh("trap '' HUP; while :; do echo aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa; done"), || {}).unwrap();
        run(&mut t, |t, _| t.screen_text().contains('a'));
        if i % 2 == 0 {
            // Nobody reads for a while: the queue is full and the program waits.
            std::thread::sleep(Duration::from_millis(60));
        }
        let start = Instant::now();
        t.stop();
        drop(t);
        assert!(start.elapsed() < Duration::from_millis(100), "the window waited {:?}", start.elapsed());
    }
    wait_for_closed(Duration::from_secs(5));
}

/// A program that reads nothing: what does not fit is refused as a whole.
#[cfg(unix)]
#[test]
fn input_that_is_not_read() {
    let p = Pty::start(&sh("stty raw -echo; echo ready; exec sleep 1007"), 80, 24, || {}).unwrap();
    let start = Instant::now();
    while !matches!(p.try_read(), Some(PtyEvent::Output(b)) if b.starts_with(b"ready")) {
        assert!(start.elapsed() < Duration::from_secs(5));
    }
    assert!(p.write(vec![b'x'; 600_000]));
    std::thread::sleep(Duration::from_millis(50));
    assert!(p.write(vec![b'x'; 600_000]));
    assert!(!p.write(vec![b'x'; 600_000]));
    assert!(p.write("still"));
}

/// Many sizes in a row while output runs: the program sees the last one.
#[cfg(unix)]
#[test]
fn resizing_while_it_writes() {
    let mut t = term();
    t.start(&sh("trap 'stty size' WINCH; i=0; while [ $i -lt 400 ]; do echo line $i; i=$((i+1)); sleep 0.002; done; echo; echo last; stty size"), || {}).unwrap();
    let mut n = vec![];
    for i in 0..120 {
        t.resize(300 + (i * 37) % 900, 200 + (i * 53) % 500, 1.0);
        t.process(Duration::from_millis(3), &mut n);
        std::thread::sleep(Duration::from_millis(4));
    }
    t.resize(640, 400, 1.0);
    let (c, r) = t.columns_rows();
    run(&mut t, |t, _| t.screen_text().contains(&format!("last\n{r} {c}")));
}

#[cfg(unix)]
#[test]
fn a_real_shell() {
    let mut t = term();
    let c = ShellCommand { program: "/bin/bash".into(), arguments: vec!["--norc".into(), "--noprofile".into()], environment: vec![("PS1".into(), "$ ".into()), ("LC_ALL".into(), "C.UTF-8".into())], ..Default::default() };
    t.start(&c, || {}).unwrap();
    run(&mut t, |t, _| t.screen_text().contains('$'));
    for k in "echo tiếng $((6*7)); stty size".chars() {
        t.text(&k.to_string());
    }
    t.key(&KeyEvent::named(NamedKey::Enter, Mods::default()));
    let (c, r) = t.columns_rows();
    let size = format!("{r} {c}");
    run(&mut t, |t, _| t.screen_text().contains("tiếng 42") && t.screen_text().contains(&size));
    t.resize(400, 300, 1.0);
    let (c, r) = t.columns_rows();
    let size = format!("{r} {c}");
    t.text("stty size\r");
    run(&mut t, |t, _| t.screen_text().contains(&size));
    t.text("sleep 5\r");
    run(&mut t, |t, _| t.has_running_command());
    t.key(&KeyEvent::text("c", Mods { ctrl: true, ..Default::default() }));
    run(&mut t, |t, _| !t.has_running_command());
    t.text("exit 3\r");
    run(&mut t, |_, n| n.contains(&Notice::Exit(3)));
    assert!(!t.is_running());
}

#[cfg(unix)]
#[test]
fn a_flood_of_output() {
    let mut t = term();
    let c = sh("seq 1 3000000; echo END");
    let start = Instant::now();
    t.start(&c, || {}).unwrap();
    let mut n = vec![];
    let mut worst = Duration::ZERO;
    while !n.contains(&Notice::Exit(0)) {
        let s = Instant::now();
        t.process(Duration::from_millis(5), &mut n);
        worst = worst.max(s.elapsed());
        assert!(start.elapsed() < Duration::from_secs(30));
    }
    println!("23 MB of output in {:?}, at most {worst:?} at a time", start.elapsed());
    assert!(t.screen_text().ends_with("3000000\nEND"));
    let mut px = vec![0; 800 * 500 * 4];
    let s = Instant::now();
    for _ in 0..20 {
        t.paint(&mut Canvas::new(&mut px, 800, 500));
    }
    println!("a frame: {:?}", s.elapsed() / 20);
}

#[test]
fn lines_of_the_last_command() {
    let mut t = term();
    let mut n = vec![];
    let lines = |t: &Terminal| t.output_lines(5000).into_iter().map(|l| l.text).collect::<Vec<_>>();
    t.feed(b"$ make", &mut n);
    t.mark_command();
    t.feed("\r\na.c:1: x\r\nthư mục/b.c:2\r\n$ clear; make".as_bytes(), &mut n);
    let l = t.output_lines(5000);
    assert_eq!(l[1].text, "thư mục/b.c:2");
    let at = l[1].text.find("b.c").unwrap();
    assert_eq!((l[1].cell(at).column.0, l[1].byte(l[1].cell(at))), (8, at));
    t.mark_command();
    t.feed(b"\r\n\x1b[H\x1b[2J\x1b[3Jc.c:3\r\nd.c:4\r\n", &mut n);
    assert_eq!(lines(&t), ["c.c:3", "d.c:4"]);
    // The command wraps: its own rows are no output.
    t.feed(format!("$ cat {}", "x".repeat(300)).as_bytes(), &mut n);
    t.command = Some(t.absolute(alacritty_terminal::index::Line(2)) + 1);
    t.feed(b"\r\ne.c:5", &mut n);
    assert_eq!(lines(&t), ["e.c:5"]);
}

#[test]
fn prompts_without_typed_text() {
    let mut t = term();
    let mut n = vec![];
    t.feed(b"user@host:~$ ", &mut n);
    assert!(t.at_empty_prompt());
    t.text("l");
    assert!(!t.at_empty_prompt());
    t.type_in("\r");
    assert!(t.at_empty_prompt());
    t.feed(b"\r\nName: ", &mut n);
    assert!(!t.at_empty_prompt());
}

/// The same on Windows, with the Command Prompt and PowerShell.
#[cfg(windows)]
mod on_windows {
    use super::*;

    fn cmd(arguments: &[&str]) -> ShellCommand {
        ShellCommand { program: "cmd.exe".into(), arguments: arguments.iter().map(|a| a.to_string()).collect(), ..Default::default() }
    }
    fn running(image: &str) -> usize {
        let o = std::process::Command::new("tasklist").args(["/FI", &format!("IMAGENAME eq {image}"), "/FO", "CSV", "/NH"]).output().unwrap();
        String::from_utf8_lossy(&o.stdout).lines().filter(|l| l.to_lowercase().contains(&image.to_lowercase())).count()
    }

    #[test]
    fn a_real_shell() {
        let mut t = term();
        t.start(&cmd(&["/Q", "/K", "prompt $G"]), || {}).unwrap();
        run(&mut t, |t, _| t.screen_text().contains('>'));
        t.text("echo 6x7=%PROCESSOR_ARCHITECTURE%\r");
        run(&mut t, |t, _| t.screen_text().contains("6x7=AMD64") || t.screen_text().contains("6x7=ARM64"));
        assert!(!t.has_running_command());
        t.text("ping -n 30 127.0.0.1\r");
        // A program hears Ctrl+C once it is at the console, some milliseconds after Windows has started it.
        run(&mut t, |t, _| t.has_running_command() && t.screen_text().contains("TTL="));
        t.key(&KeyEvent::text("c", Mods { ctrl: true, ..Default::default() }));
        run(&mut t, |t, _| !t.has_running_command());
        t.text("exit 3\r");
        run(&mut t, |_, n| n.contains(&Notice::Exit(3)));
    }

    #[test]
    fn letters_of_every_kind() {
        let mut t = term();
        t.start(&cmd(&["/Q", "/K", "chcp 65001"]), || {}).unwrap();
        run(&mut t, |t, _| t.screen_text().contains("65001"));
        t.text("echo Tiếng Việt: đường, ắ ề ữ\r");
        run(&mut t, |t, _| t.screen_text().matches("Tiếng Việt: đường, ắ ề ữ").count() >= 2);
    }

    #[test]
    fn nothing_is_left_running() {
        let mut t = term();
        t.start(&cmd(&["/Q", "/K", "prompt $G"]), || {}).unwrap();
        run(&mut t, |t, _| t.screen_text().contains('>'));
        // In the background, and with a console of its own that hears nothing of the closing.
        let before = running("PING.EXE");
        t.text("start /B ping -n 600 127.0.0.1 >NUL\r");
        t.text("start /MIN ping -n 601 127.0.0.1\r");
        run(&mut t, |_, _| running("PING.EXE") >= before + 2);
        assert!(t.has_running_command());
        let start = Instant::now();
        t.stop();
        assert!(start.elapsed() < Duration::from_millis(100));
        wait_for_closed(Duration::from_secs(10));
        println!("ended in {:?}", start.elapsed());
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(running("PING.EXE"), before);
    }

    #[test]
    fn the_rest_after_cmd_c_stands_as_it_is() {
        let mut t = term();
        t.start(&cmd(&["/c", "echo \"a b\" & exit 5"]), || {}).unwrap();
        run(&mut t, |t, n| n.contains(&Notice::Exit(5)) && t.all_text().contains("\"a b\""));
        let mut t = term();
        let e = t.start(&ShellCommand { program: "C:\\no\\such.exe".into(), ..Default::default() }, || {}).unwrap_err();
        assert!(e.contains("CreateProcess, error"), "{e}");
        let e = t.start(&ShellCommand { program: "cmd.exe".into(), directory: Some("C:\\no\\such".into()), ..Default::default() }, || {}).unwrap_err();
        assert!(e.contains("error 267"), "{e}");
    }

    #[test]
    fn a_flood_and_a_close_in_the_middle() {
        let mut t = term();
        let start = Instant::now();
        t.start(&cmd(&["/Q", "/c", "for /L %i in (1,1,20000) do @echo line %i"]), || {}).unwrap();
        let mut n = vec![];
        while !n.iter().any(|n| matches!(n, Notice::Exit(_))) {
            t.process(Duration::from_millis(5), &mut n);
            assert!(start.elapsed() < Duration::from_secs(60));
        }
        assert!(t.all_text().trim_end().ends_with("line 20000"), "{}", t.screen_text());
        println!("20,000 lines in {:?}", start.elapsed());
        for _ in 0..4 {
            let mut t = term();
            t.start(&cmd(&["/Q", "/c", "for /L %i in (1,1,100000000) do @echo aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"]), || {}).unwrap();
            run(&mut t, |t, _| t.screen_text().contains("aaa"));
            let start = Instant::now();
            t.stop();
            assert!(start.elapsed() < Duration::from_millis(100));
        }
        let start = Instant::now();
        wait_for_closed(Duration::from_secs(20));
        assert!(start.elapsed() < Duration::from_secs(15));
    }

    #[test]
    fn powershell_with_its_marks() {
        let mut t = term();
        let c = ShellCommand { program: "powershell.exe".into(), arguments: vec!["-NoLogo".into(), "-NoProfile".into()], ..Default::default() };
        t.start(&c, || {}).unwrap();
        let start = Instant::now();
        let mut n = vec![];
        while !t.screen_text().contains("PS ") {
            t.process(Duration::from_millis(5), &mut n);
            std::thread::sleep(Duration::from_millis(5));
            assert!(start.elapsed() < Duration::from_secs(40), "{}", t.all_text());
        }
        t.text("\"$(6*7) tiếng\"\r");
        run(&mut t, |t, _| t.screen_text().contains("42 tiếng"));
        t.text("exit 9\r");
        run(&mut t, |_, n| n.contains(&Notice::Exit(9)));
    }

    /// From the original's test_terminal_session: the first size counts, and Ctrl+C reaches what PowerShell runs even
    /// when this program was started by one that ignores it, which every child would take over.
    #[test]
    fn the_first_size_and_ctrl_c_in_powershell() {
        unsafe { windows_sys::Win32::System::Console::SetConsoleCtrlHandler(None, 1) };
        let mut t = term();
        t.resize(700, 420, 1.0);
        let (columns, rows) = t.columns_rows();
        let size = format!("is {columns}x{rows}");
        let c = ShellCommand { program: "powershell.exe".into(), arguments: vec!["-NoLogo".into(), "-NoProfile".into(), "-NoExit".into(), "-Command".into(), "$s = $Host.UI.RawUI.WindowSize; \"is $($s.Width)x$($s.Height)\"".into()], ..Default::default() };
        t.start(&c, || {}).unwrap();
        let start = Instant::now();
        let mut n = vec![];
        while !(t.all_text().contains(&size) && t.screen_text().contains("PS ")) {
            t.process(Duration::from_millis(5), &mut n);
            std::thread::sleep(Duration::from_millis(5));
            assert!(start.elapsed() < Duration::from_secs(40), "{}", t.all_text());
        }
        t.text("ping -n 60 127.0.0.1\r");
        run(&mut t, |t, _| t.has_running_command());
        std::thread::sleep(Duration::from_millis(700));
        t.key(&KeyEvent::text("c", Mods { ctrl: true, ..Default::default() }));
        run(&mut t, |t, _| !t.has_running_command());
    }
}

/// One screen as lines of text and runs of looks, to compare with what `tools/reference/terminals.mjs` says of xterm.js.
fn picture(t: &Terminal) -> serde_json::Value {
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::{Column, Point};
    use alacritty_terminal::term::{cell::Flags, TermMode};
    use alacritty_terminal::vte::ansi::Color;
    let g = t.term.grid();
    let columns = t.columns_rows().0;
    let color = |c: Color| match c {
        Color::Named(n) if (n as usize) < 16 => (n as usize).to_string(),
        Color::Named(_) => "d".to_owned(),
        Color::Indexed(i) => i.to_string(),
        Color::Spec(c) => format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b),
    };
    let row = |l: Line| {
        let mut s = String::new();
        for x in 0..columns {
            let c = &g[Point::new(l, Column(x))];
            if !c.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                s.push(c.c);
                s.extend(c.zerowidth().into_iter().flatten());
            }
        }
        s.trim_end_matches(' ').to_owned()
    };
    let looks = |l: Line| {
        let (mut runs, mut last) = (vec![], String::new());
        for x in 0..columns {
            let c = &g[Point::new(l, Column(x))];
            if c.flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            let mut a = format!("{}/{}/", color(c.fg), color(c.bg));
            for (f, letter) in [(Flags::BOLD, 'b'), (Flags::DIM, 'f'), (Flags::ITALIC, 'i'), (Flags::ALL_UNDERLINES, 'u'), (Flags::INVERSE, 'r'), (Flags::HIDDEN, 'h'), (Flags::STRIKEOUT, 's')] {
                // A link has a line under it.
                if c.flags.intersects(f) || letter == 'u' && c.hyperlink().is_some() {
                    a.push(letter);
                }
            }
            if a == "d/d/" {
                a.clear();
            }
            if a != last {
                runs.push(format!("{x}:{}", if a.is_empty() { "d/d/" } else { &a }));
                last = a;
            }
        }
        runs.join(" ")
    };
    let screen = || (0..t.columns_rows().1).map(|l| Line(l as i32));
    let history = g.history_size() as i32;
    let m = t.term.mode();
    let mouse = [(TermMode::MOUSE_MOTION, "any"), (TermMode::MOUSE_DRAG, "drag"), (TermMode::MOUSE_REPORT_CLICK, "vt200")].iter().find(|f| m.contains(f.0)).map_or("none", |f| f.1);
    serde_json::json!({
        "x": g.cursor.point.column.0, "y": g.cursor.point.line.0,
        "rows": screen().map(row).collect::<Vec<_>>(), "at": screen().map(looks).collect::<Vec<_>>(),
        "hist": (1..=history.min(30)).rev().map(|l| row(Line(-l))).collect::<Vec<_>>(),
        "wraps": screen().map(|l| g[Point::new(l, Column(columns - 1))].flags.contains(Flags::WRAPLINE) as u8).collect::<Vec<_>>(),
        "alt": m.contains(TermMode::ALT_SCREEN),
        "modes": [m.contains(TermMode::APP_CURSOR), m.contains(TermMode::APP_KEYPAD), m.contains(TermMode::BRACKETED_PASTE), m.contains(TermMode::INSERT), mouse, m.contains(TermMode::ORIGIN), m.contains(TermMode::FOCUS_IN_OUT), m.contains(TermMode::LINE_WRAP)],
    })
}

pub(crate) fn sized(columns: usize, rows: usize, t: &mut Terminal) {
    let (left, pad) = t.inset();
    let (w, h) = ((columns as f32 + 0.5) * t.cell_w + left + pad + 14.0, (rows as f32 + 0.5) * t.cell_h + 2.0 * pad);
    t.resize(w as u32, h as u32, 1.0);
    assert_eq!(t.columns_rows(), (columns, rows));
}

/// Lines that wrap anew take the blank rows below; the row that the console names for its cursor stays the right one.
#[test]
fn another_size() {
    let new = |pulls: bool, text: &str| {
        let mut t = Terminal::new(Appearance { scrollback: 1000, ..Default::default() }, Rc::new(TermTheme::default()));
        t.term.pulls_history = pulls;
        sized(30, 8, &mut t);
        t.feed(text.as_bytes(), &mut vec![]);
        t
    };
    let state = |t: &Terminal| (t.screen_text(), t.term.grid().cursor.point.line.0, t.term.grid().cursor.point.column.0, t.scroll_state().0);
    for pulls in [true, false] {
        let mut t = new(pulls, "012345678901234567890123456789\r\nPS> ");
        sized(20, 8, &mut t);
        assert_eq!(state(&t), ("012345678901234567890123456789\nPS>".into(), 2, 4, 0));
        sized(40, 3, &mut t);
        assert_eq!(state(&t), ("012345678901234567890123456789\nPS>".into(), 1, 4, 0));
    }
    // More rows: from the history, or blank ones where a console believes them blank.
    let many: String = (0..20).map(|n| format!("line {n}\r\n")).collect::<String>() + "PS> ";
    let mut t = new(true, &many);
    sized(30, 10, &mut t);
    assert_eq!((state(&t).1, t.screen_text().lines().next().unwrap()), (9, "line 11"));
    let mut t = new(false, &many);
    sized(30, 10, &mut t);
    assert_eq!((state(&t).1, t.screen_text().lines().next().unwrap()), (7, "line 13"));
}

/// Whatever the sizes, no letter is lost or doubled, and the cursor stays on its letter.
#[test]
fn many_sizes_keep_every_letter() {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    for round in 0..300 {
        let mut t = Terminal::new(Appearance { scrollback: 4000, ..Default::default() }, Rc::new(TermTheme::default()));
        t.term.pulls_history = round % 2 == 0;
        sized(10 + next(60), 4 + next(20), &mut t);
        let mut lines = vec![];
        for n in 0..next(40) {
            let piece = ["漢字", "ab c", "ề", "x", "👩\u{200d}💻", "-----------", "\x1b[31mr\x1b[0m"];
            lines.push(format!("{n}:{}", (0..next(40)).map(|_| piece[next(piece.len())]).collect::<String>()));
        }
        t.feed((lines.join("\r\n") + "\r\n@").as_bytes(), &mut vec![]);
        // On the sign, not behind it.
        t.feed(b"\x08", &mut vec![]);
        let letters = |t: &Terminal| t.all_text().replace(['\n', ' '], "");
        let before = letters(&t);
        for _ in 0..12 {
            let (c, r) = (2 + next(120), 1 + next(40));
            sized(c, r, &mut t);
            assert_eq!(letters(&t), before, "round {round}, {c} x {r}");
            let g = t.term.grid();
            assert_eq!(g[g.cursor.point].c, '@', "round {round}, {c} x {r}\n{}", t.screen_text());
            if t.term.pulls_history {
                let whole = t.output_lines(5000).iter().filter(|l| !l.text.trim().is_empty()).count();
                assert_eq!(whole, lines.len() + 1);
            }
        }
    }
}

/// What xterm.js 6 answers to the questions of programs, and so what 1.1.1 did.
#[test]
fn answers_to_programs() {
    for (asked, answer) in [
        ("\x1b[6n", "\x1b[1;3R"),
        ("\x1b[5n", "\x1b[0n"),
        ("\x1b[c", "\x1b[?1;2c"),
        ("\x1b[0c", "\x1b[?1;2c"),
        ("\x1b[>c", "\x1b[>0;276;0c"),
        ("\x1b[?6n", "\x1b[?1;3R"),
        ("\x1b[?2004$p", "\x1b[?2004;2$y"),
        ("\x1b[?25$p", "\x1b[?25;1$y"),
        ("\x1b[?1049$p", "\x1b[?1049;2$y"),
        ("\x1b[4$p", "\x1b[4;2$y"),
        ("\x1bP$qm\x1b\\", "\x1bP1$r0m\x1b\\"),
        ("\x1bP$qr\x1b\\", "\x1bP1$r1;24r\x1b\\"),
        ("\x1bP$q q\x1b\\", "\x1bP1$r1 q\x1b\\"),
        ("\x1bP$q\"p\x1b\\", "\x1bP1$r61;1\"p\x1b\\"),
    ] {
        let mut t = Terminal::new(Appearance::default(), Rc::new(TermTheme::default()));
        sized(80, 24, &mut t);
        t.feed(format!("ab{asked}").as_bytes(), &mut vec![]);
        assert_eq!(String::from_utf8_lossy(&t.said.borrow()), answer, "{asked:?}");
    }
}

/// Plays sequences written by chance and writes the screens they leave, for `EUKLID_CASES=file EUKLID_SCREENS=file`.
#[test]
fn screens_to_compare() {
    let (Ok(from), Ok(to)) = (std::env::var("EUKLID_CASES"), std::env::var("EUKLID_SCREENS")) else { return };
    let mut out = String::new();
    for l in std::fs::read_to_string(from).unwrap().lines() {
        out += &format!("{}\n", picture(&played(&serde_json::from_str(l).unwrap())));
    }
    std::fs::write(to, out).unwrap();
}

/// Sequences written by chance, and the letters, looks, modes and history that xterm.js 6 has after them (1.1.1 draws with it).
/// Written by `tools/reference/terminals.py`; what xterm.js does by mistake is left out there.
#[test]
fn sequences_by_chance_as_in_xterm() {
    let mut wrong = vec![];
    let cases = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests-data/random.jsonl")).unwrap();
    for l in cases.lines() {
        let case: serde_json::Value = serde_json::from_str(l).unwrap();
        let got = picture(&played(&case));
        if let Some((k, v)) = case["screen"].as_object().unwrap().iter().find(|(k, v)| got[k.as_str()] != **v) {
            wrong.push(format!("{:?}\n  {k} is {}\n  should be {v}", case["s"], got[k]));
        }
    }
    assert!(cases.lines().count() > 300 && wrong.is_empty(), "{} differ\n{}", wrong.len(), wrong.iter().take(5).cloned().collect::<Vec<_>>().join("\n"));
}

fn played(case: &serde_json::Value) -> Terminal {
    let n = |v: &serde_json::Value| v.as_u64().unwrap() as usize;
    let mut t = Terminal::new(Appearance { scrollback: 1000, ..Default::default() }, Rc::new(TermTheme::default()));
    t.term.pulls_history = case["win"] != true;
    sized(n(&case["c"]), n(&case["r"]), &mut t);
    for s in case["s"].as_array().unwrap() {
        match s.as_str() {
            Some(s) => t.feed(s.as_bytes(), &mut vec![]),
            None => sized(n(&s[0]), n(&s[1]), &mut t),
        }
    }
    t
}

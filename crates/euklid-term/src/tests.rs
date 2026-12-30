use crate::*;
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
    let mut t = Terminal::new(Appearance { scrollback: 1000, ..Default::default() }, Rc::new(TermTheme::default()));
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

#[cfg(unix)]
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

#[cfg(unix)]
#[test]
fn a_real_shell() {
    let mut t = term();
    let c = ShellCommand { program: "/bin/bash".into(), arguments: vec!["--norc".into(), "--noprofile".into()], environment: vec![("PS1".into(), "$ ".into())], ..Default::default() };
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
    let c = ShellCommand { program: "/bin/sh".into(), arguments: vec!["-c".into(), "seq 1 3000000; echo END".into()], ..Default::default() };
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

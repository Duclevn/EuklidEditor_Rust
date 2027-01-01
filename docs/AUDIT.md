# Audit, 30 December 2026

A look over the whole port for its interface, its speed and its code. It follows the published criteria of three
skills: *impeccable* (hierarchy, clarity, states, spacing), *UI UX Pro Max* (contrast, keyboard, labels, target sizes,
feedback) and *tech-debt-audit* (nine kinds of debt, findings with a place and a severity). The skills themselves could
not be run here; their public checklists were followed by hand.

## In short

1. The window is quick: a key is on the screen about 4 ms after it is pressed, also in a file of 107 MB (table below).
2. No part of the program is a browser engine, and nothing from the network is loaded by a preview.
3. The largest debt is **size**: two functions of over 400 lines, and a program of 70 MB on Windows, where the engine for
   Mermaid takes most, about 13 MB.
4. The window is tested by the real program: 35 runs in `tools/window_test.py`, 46 in `tools/behaviour_test.py` after the
   interface tests of 1.1.1, commands in any order checked against what the window shows in `tools/random_state.py`, every one of the 168 commands in one state
   after another in `tools/every_command.py`, keys and mouse at random in `tools/random_window.py`, files that are made,
   changed, renamed and killed at random in `tools/random_files.py`.
5. **Windows** is a runner of GitHub: the tests, ConPTY, files, ways to end, times beside 1.1.1. Not seen there: a graphics
   card, screens at 125 % and more, Unikey and other input methods, Claude Code in the terminal.

*31 December:* this page was written on the 30th; what has changed since is noted in place.

## How it is built

`euklid-core` knows nothing of a window: line commands, search, encodings, settings, sessions. `euklid-paint` draws text and
shapes into a picture. `euklid-edit`, `euklid-term` and `euklid-preview` each hold a state and paint it. `euklid-app` is one
`App` in the main thread; it hands pictures and small models to Slint and takes keys and presses back. Work that can take
long runs in a thread and comes back through `slint::invoke_from_event_loop`. Dependencies go one way, and there are no
cycles.

## Speed

Release build, Linux, 4 virtual cores, software drawing, window of 1280 × 860. Medians; `EUKLID_LOG=frames` shows them.

| | |
|---|---|
| Start until the first frame | 55 to 75 ms |
| Key until it is drawn, small file | 4.3 ms |
| Key until it is drawn, 200,000 lines of Python | 4.5 ms |
| Key until it is drawn, log of 107 MB | 5.6 ms |
| Key until it is drawn, terminal | 1.9 ms |
| Key until it is drawn, with the Markdown preview beside it | 3.4 ms |
| Turn of the wheel, 200,000 lines | 4.2 ms |
| Turn of the wheel, preview | 2.5 ms |
| Opening the log of 107 MB | 0.3 s |
| Each letter in the find bar over 107 MB | 27 ms (46 ms at most) |
| Memory, one small file | 45 MB |

These are times inside the program; the screen adds its own. On a Windows runner, beside 1.1.1:
a key in a small file 2.3 ms against 3.0 ms, in 200,000 lines 1.8 ms against 4.8 ms; 20 files open and each seen once,
85 MB against 457 MB; start 0.08 s against 0.13 s.

## Interface: what was found

| Finding | State |
|---|---|
| No key worked on the start page, because what takes the keys was hidden | fixed |
| Ctrl+Shift+E from the search showed the tree but left the keys with the editor, so Delete removed a letter there | fixed |
| Light theme: the title of the active terminal tab was dark on dark | fixed |
| Default theme: lines between menu items could not be seen; hover was lost on raised surfaces | fixed |
| Errors under 4.5 : 1 on raised surfaces in two themes | fixed; a test now checks the contrast of some 40 pairs of colours in each theme |
| Dark theme: Mermaid's dark boxes stood on a white sheet | fixed, drawn on the page itself as in 1.1.1 |
| Narrow window: Help lay under Read mode | fixed, the words go first and then the switch |
| Matches in the search results ran together into one block | fixed |
| After Select All in a long text, or after scrolling, no key did anything: the field that hears the keys stood at the caret, and Slint takes the keys from what is clipped away | fixed, with a test |
| Document Only with two groups was blank | fixed, with a test |
| Only the line with the caret is given to screen readers | open |
| The first button of a dangerous question (Delete, Reset) is also the one Enter presses, as in 1.1.1 | kept |

## Code: what was found

| ID | Kind | Where | Severity | Effort | Finding | What to do |
|---|---|---|---|---|---|---|
| A1 | Data loss | `euklid-core/src/session.rs` | High | S | One unsaved text over 16 MB kept every other unsaved text from being saved | **fixed**, with a test |
| A2 | Speed | `euklid-app/src/sessions.rs` | Medium | S | Unsaved texts were written while the window waited, every two seconds | **fixed**, in a thread |
| A3 | Speed | `euklid-app/src/palette.rs` | Medium | S | Ctrl+P read the whole folder first | **fixed**, in a thread; the last list is shown at once |
| A4 | Speed | `euklid-app/src/finding.rs` | Medium | M | Find ran an expression over every line | **fixed**, by parts of 1 MB; a test compares both ways |
| A5 | Speed | `euklid-app/src/app.rs` | Medium | S | A key gave two frames, the second one up to 16 ms later | **fixed** |
| A6 | Speed | `euklid-app/src/documents.rs` | Medium | M | A long log that grows was read and replaced in the main thread, and carets were lost | **fixed**, read in a thread and changed in one place, with a test |
| A7 | Observability | `euklid-app/src/main.rs` | Medium | S | A fault left no trace on Windows, where there is no console | **fixed**, `crash.log` in the settings folder holds the place, never any text |
| A8 | Test debt | `crates/euklid-app` | High | L | The window was only tested by hand and with throw-away scripts | **done for the most part**, see 4 above; add a case for each fault that is found. `tools/random_files.py` and `tools/random_window.py` do anything in any order |
| A9 | Structure | `euklid-app/src/run.rs` (`run`) | Medium | M | One `match` of 460 lines does all commands | **fixed**, a function each for files, text, view, Explorer and terminal |
| A10 | Structure | `euklid-syntax/src/generic.rs` (`line`) | Medium | M | One function of 460 lines colours most languages | cut out strings, numbers and comments |
| A11 | Structure | `euklid-app/src/app.rs` (`App`) | Medium | L | Everything hangs on one structure, and `RefCell` faults only show when they happen | keep borrows short; move terminals and panes into types of their own |
| A12 | Dependencies | `vendor/` | Medium | M | Four changed copies of other people's crates (`plantuml-core`, `parley_engine`, Slint's software renderer and its window backend) do not get updates by themselves | offer the changes to their authors |
| A16 | Privacy | `euklid-preview/src/draw.rs` | High | S | An SVG or a diagram could name a file or a share of the network, and drawing it opened that file | **fixed**, only pictures inside the text are drawn, with a test |
| A13 | Size | `Cargo.toml` | Low | M | 82 MB on Windows, 98 MB on Linux, some 40 MB packed; Mermaid's engine is the largest part, and the HTML engine added 12 MB | leave out diagram kinds nobody uses, or accept it |
| A14 | Dependencies | `Cargo.lock` | Low | S | Several versions of `skrifa`, `read-fonts`, `windows-sys` and `hashbrown` through others | look again when Slint and resvg are updated |
| A15 | Consistency | all crates | Low | S | Some 40 hints of Clippy, one unused dependency, three unused functions | **fixed**, three hints of style are left |

## What to do next

1. **A Windows computer with a person at it**: Unikey, a screen at 125 %, snapping, an agent in the terminal.
2. **A8**: a case for each fault that is found.
3. **A11**: terminals and panes out of `App`.
4. **Screen readers**: the whole text of an editor, not one line.

## Looks bad but is fine

- `unsafe` stands in about 20 places. All of them are for Windows: calls for file attributes, processes,
  pipes and the mouse, each a few lines long.
- `unwrap()` after `lock()`: a thread that failed while it held a lock is a fault to hear about, not to pass over.
- `let _ = remove_file(…)`: these clean up temporary files, and failing changes nothing for the person.
- The pictures of the editor and the terminal are painted whole for each frame. That takes 2 ms and saves a lot of code that
  would keep track of parts.
- `render.unsafe = true` in `markdown.rs` lets raw HTML through the Markdown parser. It goes to our own reader, which knows no
  scripts and loads nothing from the network.

## Open questions

- HTML files: stay with the reduced form, or a separate CSS engine (see [PARITY.md](PARITY.md))?
- Is 70 MB fine for a program without a browser engine, when 1.1.1 needs WebView2 beside it?

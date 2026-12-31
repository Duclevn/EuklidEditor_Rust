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
4. The window has **few tests of its own**: 30 runs of the real program in `tools/window_test.py`, for a program with
   163 commands. The rest was tried by hand.
5. **Windows** was only reached through Wine. The code for ConPTY, file attributes, the recycle bin, snapping and input
   methods waits for a real computer.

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

These are times inside the program; the screen adds its own. The Windows build under Wine takes about 7 ms for a key.
 The Qt version was not measured, so there is no comparison yet.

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
| A8 | Test debt | `crates/euklid-app` | High | L | The window was only tested by hand and with throw-away scripts | **begun**: `tools/window_test.py` drives the real program with keys and the mouse; add a case for each fault that is found. `tools/random_files.py` and `tools/random_window.py` do anything in any order |
| A9 | Structure | `euklid-app/src/run.rs` (`run`) | Medium | M | One `match` of 460 lines does all commands | one function for each menu |
| A10 | Structure | `euklid-syntax/src/generic.rs` (`line`) | Medium | M | One function of 460 lines colours most languages | cut out strings, numbers and comments |
| A11 | Structure | `euklid-app/src/app.rs` (`App`) | Medium | L | Everything hangs on one structure, and `RefCell` faults only show when they happen | keep borrows short; move terminals and panes into types of their own |
| A12 | Dependencies | `vendor/` | Medium | M | Four changed copies of other people's crates (`plantuml-core`, `parley_engine`, Slint's software renderer and its window backend) do not get updates by themselves | offer the changes to their authors |
| A16 | Privacy | `euklid-preview/src/draw.rs` | High | S | An SVG or a diagram could name a file or a share of the network, and drawing it opened that file | **fixed**, only pictures inside the text are drawn, with a test |
| A13 | Size | `Cargo.toml` | Low | M | 82 MB on Windows, 98 MB on Linux, some 40 MB packed; Mermaid's engine is the largest part, and the HTML engine added 12 MB | leave out diagram kinds nobody uses, or accept it |
| A14 | Dependencies | `Cargo.lock` | Low | S | Several versions of `skrifa`, `read-fonts`, `windows-sys` and `hashbrown` through others | look again when Slint and resvg are updated |
| A15 | Consistency | all crates | Low | S | Some 40 hints of Clippy, one unused dependency, three unused functions | **fixed**, three hints of style are left |

## If only five things are done next

1. **A real Windows computer** (terminal, IME, snapping, recycle bin): most of what is not known is there.
2. **A8**: more cases for the window: compare, two groups, Find in Files, the previews' links.
3. **A9**: `run` by menus; it is the file that every new command touches.
4. **A11**: terminals and panes out of `App`.
5. **Screen readers**: the whole text of an editor, not one line.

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

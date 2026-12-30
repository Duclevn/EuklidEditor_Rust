# Parity with Euklid Editor 1.1.1

What the Qt version does, and where the Rust version stands. Read from the 1.1.1 source, its User Guide and its docs.

- **Yes**: works in the window and was tried there.
- **Core**: written and tested, not yet connected to the window.
- **Partly**: works with the gaps named.
- **Proof**: shown to work in a test program.
- **No**: not started.
- **Choice**: needs a decision, see the end.

"Tried" means Linux unless a line says otherwise. On Windows only Wine has been used so far: opening, typing, saving,
closing, Markdown, PDF and handing files to the open window work there; the terminal does not run in Wine.

## Files and windows

| Feature | State | Notes |
|---|---|---|
| New, open, open with drag and drop, recent files and folders | Yes | drag and drop not tried |
| Save, Save As, Save All, Revert | Yes | |
| Atomic save that keeps rights, links and attributes | Yes | the Windows part is written, not tried |
| Conflict when a file changed on disk; reload when it did not change here | Yes | at once; carets, folds and bookmarks stay, and Undo brings the text of before back |
| Change marks beside lines (added, changed, deleted) | Yes | |
| UTF-8, UTF-16, UTF-32 with their marks; raw bytes | Yes | |
| Reopen and save with 13 code pages | Yes | |
| Line endings: shown, converted | Yes | |
| Tabs: move, close, reopen, close others, modified dot | Yes | |
| Two editor groups on the same or other files | Yes | |
| Unsaved work and tabs come back after a restart (hot exit) | Yes | |
| One window per profile; files handed to the open window; `--profile`, `--new-window`, `--wait` | Yes | `euklid` and `euklid-wait` in the terminal, tried with `git commit` |
| Own title bar with menus, command centre, window buttons | Yes | snapping on Windows not tried |
| Closing by X, File > Exit and Alt+F4 | Yes | tried in Wine too |
| Export as PDF | Yes | also from HTML, OpenAPI, Mermaid, PlantUML and SVG; text can be selected, headings are the outline |

## Editing

| Feature | State | Notes |
|---|---|---|
| Large files | Yes | a million lines (38 MB) in the window, 87 MB in the test program; the original stops at 64 MiB |
| Several cursors, rectangular selection, next occurrence, all occurrences | Yes | |
| Undo in steps, shared by both groups | Yes | |
| Line commands (move, copy, delete, sort, duplicates, trim, join, reverse) | Yes | |
| Upper, lower, title, sentence and inverted case | Yes | |
| Smart indentation, Tab and Shift+Tab, guessed indentation | Yes | |
| Brackets and quotes that close themselves | Yes | off at first, as in 1.1.1 |
| Toggle comment by language | Yes | |
| Folding, fold levels | Yes | |
| Bracket matching, Go to Bracket | Yes | |
| Word wrap, white space, line endings, rulers, indentation guides | Yes | |
| Bookmarks | Yes | |
| Syntax colours for 46 languages | Yes | own lexers with the original's word lists |
| Markdown: lists go on, tables, tasks, headings | Yes | |
| Format JSON, XML and SVG | Yes | the original's tests carried over |
| Input methods (Vietnamese) | Yes | see [proofs](proofs/README.md) |
| Base64 and URL encoding | Yes | |
| Compare files, compare with the version before a reload | Yes | over the editors, with the words that differ marked |

## Finding

| Feature | State | Notes |
|---|---|---|
| Find and replace with case, whole word, regular expressions, in the selection | Yes | |
| Bookmark matching lines | Yes | |
| Preserve case when replacing | Yes | in Find in Files, as in 1.1.1 |
| Find and replace in files | Yes | not carried over: undo of the whole replacement |
| Go to File, Command Palette, Go to Line | Yes | `name:12` opens at a line |
| Go to Symbol | Yes | also `@` in Go to File, and `name:12` for a line |
| Back and Forward | Yes | |

## Explorer

| Feature | State | Notes |
|---|---|---|
| Tree with the original's symbols, keys, natural order | Yes | |
| New file, new folder, rename, delete to the recycle bin | Yes | recycle bin on Windows not tried |
| Drag into another folder, cut, copy and paste of files | Yes | asks before a move by dragging, as 1.1.1 does |
| Follows changes on disk by itself | Yes | the folders that are open in it |

## Terminal

| Feature | State | Notes |
|---|---|---|
| Shell in a pseudo-terminal (ConPTY on Windows) | Yes | Linux tried, Windows not yet |
| VT emulation, true colour, wide characters, links, reflow | Yes | joined emoji take the width of their parts |
| Tabs: new, rename, duplicate, close, bell | Yes | |
| Bottom or right, maximised | Yes | |
| Selection, copy, paste with a question before several lines | Yes | |
| Kitty keyboard, win32-input-mode | Yes | Kitty tried; win32-input-mode is only used on Windows and not tried |
| Files dropped on it are typed as paths | Yes | tried by its code only, not with a drag |
| Marks per command, jump between commands, last output | Yes | tried with marks in the output; the PowerShell script needs Windows |
| Find in the terminal | Yes | |
| Colour schemes, fonts, cursor, scrollback | Yes | |
| Profiles in `profiles.json`, detected agents | Yes | |
| Ctrl+click on paths and links; problems with F8 | Yes | |
| Run file (F5), run selection (F9) | Yes | bash tried; the commands for PowerShell, cmd and WSL are tested as text only |
| Written files offered in the preview | Yes | |
| Change Folder after Open Folder | Yes | |
| Add to Agent, notes, file references | Yes | tried with a stand-in for Claude Code |
| Link to Claude Code (open files, selection, review changes) | Yes | tried with a test client that speaks its protocol, not with Claude Code itself; the review stands over the editors |

## Preview

| Feature | State | Notes |
|---|---|---|
| Markdown beside the text (Live preview), for each tab | Yes | own layout, see [proofs](proofs/README.md) |
| Mermaid, PlantUML, formulas | Yes | files of their own can be zoomed and moved; PlantUML is checked word by word against PlantUML 1.2026.9 on some 290 samples: sequence, activity, mind map, WBS, Gantt, timing, JSON, YAML, Salt and EBNF stand as there; class, component, use case and state diagrams hold the same boxes and links, arranged by another layout engine. Not drawn yet, and said so in the preview: nwdiag, regex, ditaa, chronology, wire, board, files, git, `dot`, formulas inside a diagram, the lollipop `()--` and `(A)` connectors |
| Alerts, footnotes, front matter, tasks, raw HTML | Yes | front matter not tried |
| OpenAPI and Swagger | Yes | drawn as Swagger UI draws it, without its engine; a member of a schema shows its type at once, not after a press |
| YAML as a tree | Yes | copy of a value or its path; find opens what is folded; no filter |
| HTML pages, scripts off | Choice | works in the reduced form |
| CSV and TSV as a table | Yes | |
| Pictures, SVG | Yes | fit, actual size, zoom at the mouse, three backgrounds |
| PDF | Yes | text selection, search, links, zoom to 600 % |
| Read mode, Back to Reading | Yes | |
| Document Only | Yes | |
| Scrolls with the text; double click goes to the line | Yes | |
| Zoom, selection, copy | Yes | |
| Find in a preview | Yes | |

## Settings and help

| Feature | State | Notes |
|---|---|---|
| `settings.json` with the same keys as 1.1.1 | Yes | |
| Settings window | Yes | |
| Default, Dark and Light themes | Yes | the original's files; the colour of errors is a little lighter in two of them, to be read on raised surfaces |
| `keybindings.json` in VS Code's format | Yes | |
| Keyboard Shortcuts and User Guide | Yes | as tabs to read, not as windows of their own |
| Screen readers | Partly | the controls are named, and the line with the caret in an editor, a preview or the terminal is exposed; not tried with a screen reader |

## What cannot be the same

- **Swagger UI** runs in a browser engine. An OpenAPI file is drawn here in its look: title, servers, tags, operations that open,
  parameters, bodies with an example and their schema, answers and the schemas as a tree. "Try it out" was off in the original too.
- **HTML files** need a browser engine to look exactly as in a browser. See the choice below.

## Choices

1. **HTML preview**: either the text, headings, lists, tables, pictures and simple colours of the page (works now, small), or
   a separate CSS engine in Rust (Blitz: closer to a browser, still young, adds many megabytes).

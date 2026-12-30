# Proofs

The three parts that could have ended this port, each tried before the rest was built. Everything here runs in one
process: no WebView2, no WebKit, no Chromium, no JavaScript engine and no Java, visible or hidden.

Tried on 30 December 2026. **Linux** is Ubuntu in a virtual screen at 100 %, debug build. **Wine** is Wine 9 with the
cross-compiled Windows x64 release build, not a real Windows PC.

## 1. The text editor

Slint has no code editor, so the text is drawn by this program into a picture that Slint shows, and a hidden text input
receives the keys and the input method.

| Tried | Linux | Wine |
|---|---|---|
| File of 1,001,250 lines (38 MB): open, jump to the end, type there | window shown in 0.14 s, 102 MB of memory | |
| 87 MB in the test program | opens and scrolls | |
| Several cursors: next occurrence, all occurrences, at line ends | right | |
| Vietnamese with Unikey (ibus-unikey, Telex): `Tieengs Vieejt` | `Tiếng Việt` | |
| Vietnamese as Unikey for Windows sends it (Backspace and Unicode packets) | | `Tiếng Việt` |
| Colours for 46 languages, folding, wrap, brackets, line commands | right | |

Known limit, on Linux with X11 only: after the first word the letters being composed are not shown until the word is
finished, because winit drops those updates. The finished text is always right.

## 2. The terminal

A pseudo-terminal (portable-pty: ConPTY on Windows) feeds the VT emulator of Alacritty, and the cells are drawn by this
program.

| Tried | Linux | Wine |
|---|---|---|
| bash, `ls --color`, vim and back | right | |
| Vietnamese typed with Unikey at the prompt | right | |
| 23 MB of output | kept up in the test program | |
| PowerShell, Command Prompt | | the shell ends at once |

**Open:** the terminal has not run on Windows. Wine's PowerShell is an empty stand-in, and its Command Prompt ends at once
in Wine's ConPTY. This has to be tried on a real PC.

![Terminal](terminal.png)

## 3. The previews

Markdown, HTML, YAML and OpenAPI become blocks of rich text that this program lays out and paints. Diagrams and formulas
are drawn by libraries in Rust.

| Kind | Drawn by | Result on Linux |
|---|---|---|
| Markdown with tables, tasks, alerts, footnotes, raw HTML | comrak, own layout | right |
| Mermaid: flowchart, sequence, class, state, ER, gantt, pie, mind map, git graph | merman | right, in the theme's colours |
| PlantUML: sequence, class, state, activity, use case, component, mind map | plantuml-little, own Graphviz layout on oxidot | right; places can differ from the Java program |
| Formulas, also `\ce{}` | ratex, KaTeX's fonts | right |
| OpenAPI 3 and Swagger 2, YAML and JSON | own reader | paths, parameters, bodies, examples, schemas |
| YAML tree, CSV and TSV | own | right |
| PDF | hayro | pages; no text selection or search yet |
| PNG, JPEG, GIF, BMP, WebP, TIFF, ICO, SVG | image, resvg | right |

The document used: [diagrams.md](diagrams.md).

![Markdown beside the text](markdown.png)
![OpenAPI](openapi.png)
![PlantUML](plantuml.png)
![Mermaid](mermaid.png)
![Formulas](formulas.png)

## Closing the window

The X button, Alt+F4 and File > Exit each end the process, with unsaved text kept for the next start (Linux and Wine).

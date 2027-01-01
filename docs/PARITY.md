# Parity with Euklid Editor 1.1.1

What the Qt version does, and where the Rust version stands. Read module by module from the 1.1.1 source and its tests,
and compared with the published program on a Windows runner and with its own preview code in a browser on a test machine.

- **Yes**: works in the window, on Linux and on Windows, and has tests of its own.
- **Partly**: works with the gaps named.

Everything known to behave otherwise than in 1.1.1 is listed under [Differences](#differences).

## Files and windows

| Feature | State | Notes |
|---|---|---|
| New, open, open with drag and drop, recent files and folders | Yes | a real drag was not tried, only its code |
| Save, Save As, Save All, Revert | Yes | also a full disk, a folder that went away, a file held by another program, a kill in the middle of a save |
| Atomic save that keeps rights, attributes, links and the streams beside a file | Yes | |
| Conflict when a file changed on disk; reload when it did not change here | Yes | at once; carets, folds and bookmarks stay, and Undo brings the text of before back |
| Change marks beside lines (added, changed, deleted) | Yes | |
| UTF-8, UTF-16, UTF-32 with their marks; raw bytes; 13 code pages | Yes | |
| Line endings: shown, converted | Yes | |
| Tabs: move, close, reopen, close others, modified dot; two editor groups | Yes | |
| Unsaved work and tabs come back after a restart or a crash (hot exit) | Yes | |
| One window per profile; files handed to the open window; `--profile`, `--new-window`, `--wait` | Yes | tried with `git commit` |
| Own title bar with menus, command centre, window buttons | Yes | snapping on Windows not tried |
| Closing by X, File > Exit, Alt+F4 and the end of the session | Yes | |
| Export as PDF | Yes | Markdown documents, as in 1.1.1; text can be selected, headings are the outline |

## Editing and finding

| Feature | State | Notes |
|---|---|---|
| Large files | Yes | a million lines (38 MB) in the window |
| Several cursors, rectangular selection, next and all occurrences | Yes | long random sequences against a simple model |
| Undo in steps, shared by both groups | Yes | |
| Line commands, case, indentation, brackets and quotes that close themselves, comments, folding, bookmarks | Yes | regions fold where 1.1.1 folds them, see below |
| Word wrap, white space, line endings, rulers, indentation guides | Yes | |
| Syntax colours for 46 languages | Yes | the lexers of 1.1.1 (Lexilla 5.4) translated to Rust, with its word lists; compared letter by letter, see below |
| Markdown: lists go on, tables, tasks, headings | Yes | |
| Format JSON, XML and SVG; Base64 and URL encoding | Yes | |
| Input methods (Vietnamese) | Yes | see [proofs](proofs/README.md) |
| Compare files, compare with the version before a reload | Yes | |
| Find and replace: case, whole word, regular expressions, in the selection, preserve case | Yes | patterns compared with PCRE2, see below |
| Find and replace in files; bookmark matching lines | Yes | |
| Go to File, Command Palette, Go to Line, Go to Symbol, Back and Forward | Yes | |

## Explorer

| Feature | State | Notes |
|---|---|---|
| Tree, new file and folder, rename, delete to the recycle bin, drag, cut, copy and paste | Yes | |
| Follows changes on disk by itself | Yes | the folders that are open in it |

## Terminal

| Feature | State | Notes |
|---|---|---|
| Shell in a pseudo-terminal (ConPTY on Windows) | Yes | no process stays behind when the window closes or is killed |
| VT emulation, true colour, wide characters, links, reflow | Yes | all 65 recordings of xterm.js that were compared |
| Tabs, bottom or right, maximised, selection, paste with a question | Yes | |
| Kitty keyboard, win32-input-mode | Yes | |
| Marks per command, jump between commands, last output | Yes | |
| Find, colour schemes, fonts, cursor, scrollback, `profiles.json`, detected agents | Yes | |
| Ctrl+click on paths and links; problems with F8; run file (F5), run selection (F9) | Yes | |
| Add to Agent, notes, file references; written files offered in the preview | Yes | tried with a stand-in for Claude Code |
| Link to Claude Code (open files, selection, review changes) | Yes | tried with Claude Code 2.1.358 itself, against a stand-in for its server: it connects, shows a change here, takes Accept, Reject and an answer given in the terminal, keeps CRLF and UTF-16, and hears of the chosen lines |

## Preview

| Feature | State | Notes |
|---|---|---|
| Markdown, Mermaid, PlantUML, formulas | Yes | measured below |
| OpenAPI and Swagger | Yes | drawn as Swagger UI draws it, without its engine |
| YAML as a tree or as text, with a filter | Yes | |
| CSV and TSV as a table | Yes | the separator is found as in 1.1.1 |
| Pictures, SVG, PDF | Yes | |
| HTML pages with their own CSS, scripts off | Yes | laid out by Blitz, an engine in Rust; no web view |
| Read mode, Live preview for each tab, Document Only, contents list | Yes | |
| Scrolls with the text; double click goes to the line; zoom, selection, copy, find | Yes | |

### How often the preview is right

Collections written by others, compared by programs with what 1.1.1 shows (its own preview code, or the library that it
used). The programs are in [`tools/reference`](../tools/reference); the collections are fetched, not kept here, where
their licence does not allow it.

| Format | Samples | The same | Otherwise |
|---|---|---|---|
| Markdown, the CommonMark and GFM examples | 1,327 | 1,301 | 26: raw HTML that 1.1.1 removes as well, and corners of nested marks |
| Markdown, 1,000 files of 14,214 others that no correction was made for | 1,000 | 963 | one mistake here in 3 files, corrected since (a closed `<script>` stood there as words); the rest is listed under Differences |
| Markdown, all 2,999 files of nine Vietnamese projects that no correction was made for | 2,999 | 2,840, and 129 with the same words and other marks around formulas | one mistake here in 2 files, corrected since: the `~` of `10~15 %` was read as the start of struck words. 16 are code that holds `style="…"`, which 1.1.1 loses |
| Markdown, README files and docs | 4,506 | 4,416 | 90: listed under Differences |
| YAML, its test suite | 406 | 402 | 4: tabs in places the standard is unsure of |
| Formulas, from real books | 3,000 | 2,696, and 250 a hair apart | 54: 28 that neither draws, 14 moved, 9 other signs, 3 drawn by one of the two |
| Formulas, from two other collections (a wiki on algorithms, and another) | 3,000 | 2,670, and 308 a hair apart | 20 only in where the number of an equation stands, 2 that neither draws; four mistakes here, corrected since |
| Formulas, all others of these collections | 21,840 | 20,027, and 1,644 a hair apart | 119 otherwise, nearly all in where the number of an equation stands; 47 that neither draws, 3 drawn only here; three mistakes here, corrected since (a last row that ends in empty cells, more columns than letters for them, thin spaces) |
| Mermaid | 1,009 | 998 drawn, against 891 in 1.1.1 | 11 are not drawn and say so |
| Mermaid, 460 diagrams of six projects that no correction was made for | 460 | all are drawn, with every word; 1.1.1 draws 449 | one mistake here in all 61 sequence diagrams, corrected since: 30 pixels less under the last row |
| Mermaid, all 701 diagrams of the same nine projects | 701 | 692 drawn with every word; the other 9 are not Mermaid, and 1.1.1 refuses them too | one mistake here in all 58 sequence diagrams, corrected since: 3 to 7 % wider, for the engine measured with the letters that are drawn and Mermaid with those of a bare page |
| PlantUML | 293 | about 240 | 16 are not drawn and say so; about 37 have the same boxes, links and words in another arrangement |
| PlantUML, diagrams of seven projects that no correction was made for | 396 | the words of all that 1.1.1 draws are there | 5 mistakes here, corrected since. 18 are drawn only here (1.1.1 gives up or takes more than 25 s); a `par2` stands below what is before it, where 1.1.1 draws it over that |
| SVG, 1,211 files that no correction was made for | 1,211 | all but one kind (labels in HTML, corrected since) | what moves is shown at its start |
| SVG, all 231 files of nine Vietnamese projects that no correction was made for | 231 | 227 the same or a hair apart | one mistake here, corrected since: a font that the file brings along (`@font-face` with its data, as Excalidraw writes it) was not used. Of the rest one has a font that this machine lacks, one only parts to be used elsewhere, and one is empty |
| OpenAPI and Swagger, real APIs, the words of all operations opened | 198 | 174 to the last word, 18 more within 1 % | 6: in 3 1.1.1 shows less (a reference it refuses, `allOf` under a member named `properties`, errors of its own); two texts made for a pattern; one was the same in a second measurement |
| OpenAPI and Swagger, other real APIs, the height of the page with all operations open, 600 and 900 px wide | 112 | 96 within 1 % (half within 0.13 %) | the rest shows addresses that 1.1.1 leaves out, or has long words by a tag |
| The same, 148 other APIs that no correction was made for | 129 that 1.1.1 shows whole | 102 to the last word, 17 more within 1 % | 10: one mistake here, corrected since (a list of objects as the value of a field); 1.1.1 shows less or gives up on the others |
| The same, 177 more APIs of 88 providers and of Backstage's own code | 163 that 1.1.1 shows whole | 98 to the last word, 34 more within 1 %, 21 within 5 % | 10: two mistakes here, corrected since (members of a base that comes again further down were missing in examples; a schema that is shut had the title of its parts). In the others 1.1.1 breaks an example by taking an address and the quote after it away, or leaves words out |
| PDF, the test files of pdf.js, page by page against PDFium | 1,119 | 928, and 39 a hair apart | 47 look otherwise (colour curves for print, slanted fallback letters, damaged files); 88 look the same, but some of their letters are found or copied otherwise; 4 have a blank page; 8 open only here and 5 only in PDFium |
| PDF, 1,004 files of seven other projects that no correction was made for | 1,004 | 751, and 16 a hair apart | two mistakes here, corrected since (a closed line was drawn too dark; the words that a part of a page says it stands for were not used). 193 look the same, and more or other text is found: that of form fields and notes, and letters that PDFium reads as others; 15 look otherwise (damaged files, forms, repeated fallback letters); 11 open only here, 18 nowhere |
| SVG: logos, flags, icons and drawings of programs | 639 | 614, and 14 a hair apart | 11: draw.io drawings with their texts in HTML, and two pictures one hundred times as tall as wide |
| SVG, the test files of resvg, against a browser | 1,861 | 1,556, and 38 a hair apart | 262: mostly corners of the standard that the engine here keeps and the browser does not, and thicker lines under text |
| SVG, 283 ways to write style, colours, sizes and letters | 283 | 265, and 2 a hair apart | 13: `clip-path` with a shape in CSS, small capitals of fonts that have none, animations |
| HTML: pages of MDN, e-mails, articles saved from news sites, against a browser without scripts | 257 | 156, and 26 a hair apart | 75: pictures that the collection lacks and the browser's own player for films, most of all; formulas in MathML; every page was drawn, in 0.1 s on average |
| HTML, 117 small pages for one feature each | 117 | 92, and 16 a hair apart | 9: listed under Differences |
| HTML, 456 pages that no correction was made for, against the frame of 1.1.1 itself | 456 | 391, and 22 a hair apart | 43: nearly all since more is shown here (SVG, `center`, `header`, styles of `<body>`); fonts of this machine for Arabic and Hindi |
| HTML, all 97 pages of the same nine projects, against 1.1.1 and a browser without scripts | 97 | 93, or with more shown than in 1.1.1 | two mistakes here, corrected since: colours that run into each other did not cover the page when `<body>` has them, and a `<canvas>` kept its place. The rest are pages that ask for a dark sheet |
| HTML, 152 small pieces, one way of CSS each | 152 | 141 | 11: listed under Differences |
| HTML, 111 ways to fill a box or the page (gradients, repeated pictures), at 100 % and at 150 % | 222 | 214 | none left that can be seen. Written after the row on 97 pages, they led to seven more corrections: grids of thin lines, repeated SVG, gradients with a size or towards a corner, colours after the end, rings, `space` and `round`, lengths at 150 % |
| HTML, 114 pages of layout as reports and dashboards have it (floats, grids, tables, lists, moved and cut boxes) | 114 | 108 | none that hides something. Nine corrections since the first round (104): words beside a float, margins there, signs of lists, `clip-path`, `position: relative` on words, captions. What is left: `subgrid`, `vector-effect`, tabs among letters of unequal width, a few pixels of other fonts |
| CSV and TSV, against the reader of Python | 1,607 | 1,600 | 7 with the line ends of old Macs, which the editor turns before |
| YAML and JSON, configuration files and data of other projects, against js-yaml and `JSON.parse` | 8,397 | 8,341, 223 of them refused by both | 1 (corrected since); 55 are read only here: tags of a program's own, `? ` before a map |
| Format Document, JSON and XML files of others | 3,184 | every file keeps every token; a second run changes nothing | 26 files that are no XML are refused, and stay as they are |
| Regular expressions, random | 40,000 | 34,141 | 5,850 are refused with a message; 9 others |
| Colours of code, 6,537 files in 40 languages that no correction was made for, each letter beside the lexers of 1.1.1 | 42.5 million letters | 99.49 % | 0.51 % are plain in 1.1.1 and have a colour here, about 200 letters have another one: listed under Differences |
| The same, JavaScript and TypeScript | 509 files, 2.9 million letters | 93.0 % | 6.2 % only here, 0.7 % otherwise: texts in backquotes, where 1.1.1 loses its way |
| Regions of code that fold in the same files: first line, last line and level | 187,006 | 99.7 % | nearly all in one sheet of icons whose brackets 1.1.1 counts below its lowest level. JavaScript and TypeScript 86.6 % of 15,341, for the texts in backquotes |
| Terminal recordings of xterm.js | 65 | 65 | |
| Terminal, sequences written by chance, each cell and its look beside xterm.js 6 | 7,000 | 99.2 % | the first round found 18 kinds of difference in rare sequences, all corrected. What is left: colours of blank cells in insert mode, wide characters without line wrap, tab stops and a saved cursor, which xterm.js keeps in a way of its own |
| Terminal on Windows, against what the console host says it has on its screen (letters, cursor), with changes of size | 4,936 steps | 99.2 % | xterm.js 6 with the settings of 1.1.1 has 91 % of them. One real mistake was found here: a narrower pane pushed rows into the history while there were blank ones below, and what was typed then landed in a wrong row. On 200 rows of sequences that were not used for it, case by case, 98.5 % are the same here and 93.6 % in xterm.js. What is left are mistakes of the console host itself |

## Settings and help

| Feature | State | Notes |
|---|---|---|
| `settings.json` with the same keys as 1.1.1; Settings window; `keybindings.json` | Yes | |
| Default, Dark and Light themes | Yes | the original's files; the colour of errors is a little lighter in two of them, to be read on raised surfaces |
| Keyboard Shortcuts and User Guide | Yes | |
| Screen readers | Partly | the controls are named, and the line with the caret is exposed; not tried with a screen reader |

## Differences

### The window

- Dialogs, Settings, Compare and About stand inside the main window, not in windows of their own.
- Menus that are taller than the window scroll; Qt sets them in columns.
- The User Guide opens as a tab; 1.1.1 has a window with a list of contents.
- Reset Settings has a button "Reset, Shortcuts Too" in place of a box to tick.

### Files

- Files up to 512 MiB open; 1.1.1 stops at 64 MiB.
- A file that is gone from the disk keeps its path while it holds unsaved text.
- Streams beside a file (on Windows) are kept on save.
- That a file changed on disk stands as a strip over the text.
- Export as PDF shows no dialog while it works; running it again cancels it.
- A picture or a PDF opens as what it is; 1.1.1 lets its bytes be edited.
- An export goes on when its document is closed.
- `--new-window` opens a second window of a profile that is in use, without keeping its tabs; 1.1.1 ends with an error.
  `--wait` works on every system.

### Writing

- Brackets: a `<` or `>` without its other half is not marked as a mistake, `->` and `=>` are no brackets, and only a colon
  that heads a block of Python is one.
- Copying with several cursors puts each part on a line of its own, and pasting as many lines as there are cursors gives
  one to each; 1.1.1 joins the parts without a break and pastes all of them at every cursor. Blocks of columns are not
  recognised when they come from another program.

### Finding

- While a document is read, Ctrl+F looks through the page itself; 1.1.1 shows the text for that. Ctrl+H and a line do show the text, as there.
- Esc in the text closes Find as well.
- "Replaced n occurrences" stays until the next change.
- Replace also takes a match that was selected by hand.
- Matches are counted in texts of more than 8 MiB too.
- Regular expressions: `\X`, `(?|…)`, verbs such as `(*SKIP)` and most calls of groups are refused with a message;
  a pattern may call itself 20 levels deep; a condition `(?(?=…)…)` with an empty branch may find nothing.

### Terminal

- The restart of an ended shell begins on a fresh screen (on Windows).
- Commands on tabs of the terminal are off while no terminal is open, and the palette leaves them out as it does every
  command that is off. In 1.1.1 they stay, and do nothing.
- Ctrl+Shift+` and Ctrl+Shift+W, a new tab and an end of it, work over an agent or a full-screen program too; 1.1.1 gives them to it.
- Shift+Page Up and Page Down scroll. Ctrl+Insert and Shift+Insert copy and paste.
- Notices stand as a strip. Agents are separate lines of the menu.

### Claude Code

- **Accept leaves the writing to Claude Code.** 1.1.1 saves an accepted change itself, and Claude Code, which writes it too,
  then reports that the file changed under its hands, and its model starts anew. Here the answer goes out first; only when
  nobody has written the file three seconds later does the editor do it.
- A change is reviewed over the editors, one at a time. It can be set aside and comes back from the status bar; Ctrl+Enter
  accepts. For the first half second no key answers.

### Colours and folds of code

Every letter that has a colour in 1.1.1 has the same one here. Some that 1.1.1 leaves plain have one, since its tables miss
their kind, and a few constructs that its lexers do not know are read as what they are:

- Python: the text in an f-string. JSON: addresses and escapes in strings, and names with a `:`.
- JavaScript, TypeScript: comments with `/**`, `let async await yield`, texts in backquotes with what stands in `${…}` (1.1.1 takes their
  words, quotes and brackets for code, and may colour the rest of the file wrongly), `#private` members (there the whole line is a
  directive), regular expressions of Groovy.
- Languages like C: `10_000` and `0_u64` are numbers. Strings between three quotes in C#, Java, Dart, Groovy, Kotlin, Scala and Swift,
  `$@"…"`, `s"…"` and `r'…'`. Rust: `c"…"`. Pascal: `'''` over lines.
- HTML, XML: tags and attributes 1.1.1 does not know, `/>`, `<?xml`, DOCTYPE, and CSS inside `<style>`.
- TOML has a lexer of its own; 1.1.1 reads it as a file of properties, with sections and keys only. A string over lines is no section.
- CoffeeScript: `///` at the start of a line ends a long expression also after a line with a comment.
- HTML, XML, PHP and SVG fold by their tags, and Markdown by its headings; 1.1.1 does not fold them.
- In a JSON or D file without a line end at its end, folding the last block hides the closing `}` of the file in 1.1.1. Not here.
- A line of more than 200,000 letters is shown without colours.

### Preview

- `.mkd`, `.mdx` and `.xhtml` have a preview too.
- YAML: keys stand in the order of the text, where 1.1.1 puts keys that are numbers first. There is no limit on the number
  of values; 1.1.1 shows the text from 20,000 on.
- Tables: what is not chosen by the heading cannot be made wider, as in 1.1.1. Find looks through the cells.
- Pictures: icons (ICO) are shown. Of an animated picture the first one is shown, and the status bar says so; 1.1.1 shows
  neither. Up to 64 million pixels are drawn, against 16 million. A double click changes between fit and actual size.
- SVG files can be fitted, zoomed and moved. Mermaid and PlantUML files too. Style that 1.1.1 strips or that stops it
  altogether is drawn: CSS rules, variables, `light-dark`, colours of today, backgrounds, gradients. Labels in
  HTML inside an SVG (`foreignObject`), as draw.io, Mermaid and Figma write them, are drawn, in the SVG preview and in
  pictures of Markdown and HTML; the SVG preview of 1.1.1 leaves them out.
- OpenAPI in a `.json` file with a mistake in the JSON shows the mistake and the text. A version that is a number
  (`swagger: 2.0` without quotes) makes no API; the file is shown as a tree. Both as in 1.1.1.
- OpenAPI: an example that is written out as XML is shown as it is; 1.1.1 puts it as a text into more XML and takes its tags away.
- PDF: notes and texts on a page that bring no picture are drawn; letters outside Western Europe in such texts are not, and
  the status bar says that something is missing.
- Pictures below the document's folder may be SVG, or lie on a network drive when the document does.
- An SVG file that cannot be drawn shows why and its text.
- OpenAPI in a `.json` file: a number beyond the largest (`1e999`) or half of a letter pair (`"\ud800"`) counts as a mistake;
  1.1.1 reads both.
- Markdown of more than 20,000 lines is drawn; 1.1.1 shows its text with a notice. Code blocks are coloured whatever their
  length, against 128 KiB for one and 512 KiB for a document there.
- Markdown: HTML in it is drawn, by the reader's own rules and without scripts, in every document. 1.1.1 draws it as far as
  Qt can, and shows it as text in a document with a diagram or a formula.
- Markdown: bare addresses are links, `~x~` strikes (the `~` of `10~15` does not), footnotes work, `\\|` in a table cell is read as GitHub does, names of
  front matter are centred. In code blocks nothing is rewritten; 1.1.1 removes `style=…` there.
- Mermaid: mind maps, architecture, the hand-drawn look and formulas are drawn. PlantUML: themes and `scale` are heeded; not
  drawn yet, and said so: nwdiag, regex, ditaa, chronology, wire, board, files, git, `dot`, formulas inside a diagram, the
  lollipop `()--` and `(A)` connectors. Class, component, use case and state diagrams are arranged by another engine.
- Formulas: `\tag` and numbers stand beside the formula; `\href` and `\html…` show their words; numbers begin anew with
  each formula; `\reflectbox`, `\mapsfrom` and some macro programming are not known.
- OpenAPI: addresses are shown as words. 1.1.1 puts "[external reference removed]" in their place and leaves out the
  lines on the terms of service, the contact and further reading of OpenAPI 3 with them.
- OpenAPI: a member of a schema shows its type at once, not after a press, and so do its values up to 24 of them. Two
  names for the same schema stand once. Values of `default` are JSON, where 1.1.1 has the likes of `List [ 1 ]`.
- OpenAPI: a reference that leads nowhere is said over the document from the start, not once its operation is open. The
  API stays readable beyond the 150 operations or 100 models from which 1.1.1 shows a part, and beyond its limit on
  the size of a document.
- OpenAPI: "Authorize" opens a list of the ways to sign in, without fields, since nothing is sent. A text that has to
  match a pattern is the shortest one, always the same. An example of more than 20,000 values is cut and says so.
- OpenAPI 3.1: members that can only be read are shown in answers; 1.1.1 leaves them out.
- HTML: tags that 1.1.1 takes away with their styles are shown: `header`, `nav`, `footer`, `label`, `center`, `font`, `svg`,
  form fields (they take no text). As in 1.1.1, no script runs, nothing comes from the network, only links into the page
  itself work, sheets in files of their own are not read, and the page is light in every theme.
- HTML, not drawn as a browser does, and the status bar says so: vertical writing (it runs across), `filter`, small
  capitals, pictures as borders, text in CSS columns (one column), formulas in MathML (plain text). Without a word of it:
  `::first-letter` and `::first-line`, `ruby`, `list-style-image`, `@container`, a shadow under text is not blurred.
- HTML, not drawn as a browser does, and without a word of it: `subgrid` (its columns are its own), `vector-effect`.
- HTML: the sheet of a page ends with the pane; in 1.1.1 it is a little higher, so that there are two bars to scroll.
- HTML: nothing moves. What a page fades or slides in is there from the start; what it repeats without end stands still.
  1.1.1 plays such movements.
- HTML: what 1.1.1 takes away and a browser heeds is heeded: `hidden`, the styles of `<body>`, `placeholder` and `size`.
  A page that cannot be laid out, or takes more
  than 20 seconds, is shown in a plain form with its text, tables and pictures, and the status bar says why.
- Scripts of India are not shaped in diagrams.

## What cannot be the same

- **Swagger UI** runs in a browser engine. An OpenAPI file is drawn here in its look. "Try it out" was off in 1.1.1 too.
- **HTML files** are laid out by another engine than a browser's. What it does not know is listed under Differences.

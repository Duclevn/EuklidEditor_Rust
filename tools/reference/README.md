# Comparing with the preview of 1.1.1

The 1.1.1 release brings its preview as a web page (`preview/` in its zip). These scripts show that page in a browser without
a window, give it the messages the old app would send, and write down what it drew. They are for a developer's machine only:
nothing here is part of the app, its build or its tests.

```sh
mkdir old && (cd old && unzip EuklidEditor-1.1.1-windows-x64.zip)     # from the releases of the original
mkdir npm && (cd npm && npm init -y && npm install @sparticuz/chromium puppeteer-core)
ls samples/*.mmd | SVG=2 node ref.mjs old.jsonl mermaid -             # what 1.1.1 draws
cargo run -p euklid-preview --example survey -- drawn samples/*.mmd   # what this app draws
ls drawn/*.svg | node measure.mjs new.jsonl -
python3 cmp.py old.jsonl new.jsonl                                    # words, places and sizes
python3 ink.py old.jsonl new.jsonl                                    # fills, lines and letters
node pair.mjs pair.png old.jsonl drawn NAME …                         # side by side
```

`ref.mjs` takes the token names from the original's `viewer/renderer/src/bridge/protocol.ts`; change the paths at its top to
where the original's source and release are. `pick.py` wrote `crates/euklid-preview/tests/data/mermaid*`.

HTML pages, against the browser without scripts and without a network:

```sh
python3 html_small.py pages > pages.txt                               # or grounds.py, layouts.py, any other list of pages
export SCALE=1.5                                                      # as on a screen of 150 %, if wanted
mkdir theirs ours && node html.mjs theirs < pages.txt
cargo run -p euklid-preview --example sites -- ours < pages.txt
python3 html.py pages.txt ours theirs
```

The terminal, against xterm.js 6 with 1.1.1's settings: `terminals.py` (its first lines say how). What the console host of
Windows believes to be on the screen is compared on Windows itself, by `crates/euklid-term/src/console_tests.rs`.
`crates/euklid-term/tests-data/keys.json` holds what xterm.js 6 (`Keyboard.ts`) and 1.1.1 (`win32input.ts`) send for each key with
Shift, Alt and Ctrl.

The colours and folds of code, against the lexers of 1.1.1 themselves, without a window:

```sh
# colours.cpp is built with the original's source, as colours.py says at its top
./colours list.txt theirs && cargo run -p euklid-syntax --example classes list.txt ours
python3 colours.py theirs ours list.txt                               # list.txt: "language<TAB>path" in each line
HTML_FOLDS=1 ./colours list.txt theirs && cargo run -p euklid-edit --example folds list.txt ours
python3 folds.py theirs ours list.txt
python3 damage.py list.txt ruby 1 50 out more.txt                     # damaged copies, which find most mistakes
python3 samples.py ./colours                                          # what the tests expect of the samples in the repository
```

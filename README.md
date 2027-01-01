# Euklid Editor in Rust

A port of [Euklid Editor](https://github.com/Duclevn/EuklidEditor) 1.1.1 from C++/Qt to Rust and
[Slint](https://slint.dev). There is no web view in it, not for the terminal, not for the previews
and not for exports: everything on screen is drawn by the program itself.

Work in progress. What is ported so far is in [docs/PARITY.md](docs/PARITY.md); what the first
experiments showed is in [docs/proofs](docs/proofs/README.md); how fast it is and what is still weak is in
[docs/AUDIT.md](docs/AUDIT.md).

## Crates

| Crate | What it holds |
| --- | --- |
| `euklid-core` | Logic without a user interface: line commands, encodings, search, formatters, settings, sessions |
| `euklid-syntax` | Colouring of 48 languages, one line at a time |
| `euklid-paint` | Drawing text and shapes into a picture that Slint shows |
| `euklid-edit` | The code editor: document, undo, cursors, folding, painting |
| `euklid-term` | The terminal: shell, escape codes, painting |
| `euklid-preview` | Markdown, Mermaid, PlantUML, maths, OpenAPI, PDF and the other previews |

## Building

Rust 1.88 or later. On Linux also `libfontconfig1-dev`.

    cargo build --release
    cargo test --workspace
    python3 tools/window_test.py    # drives the real window; needs Xvfb, xdotool and xclip
    python3 tools/behaviour_test.py # what the interface tests of 1.1.1 ask for, asked of this window
    python3 tools/random_state.py 7 # commands in any order, each followed by a look at what the window says it shows
    python3 tools/random_window.py 7 600   # 600 steps in any order; it must neither end nor hang
    EUKLID_SECONDS=60 EUKLID_SEED=7 cargo test --release --workspace --test any_order   # the previews alone, in any order

## Licence

GPL-3.0-or-later, like the original; see [LICENSE](LICENSE). The name and the logo are covered by
[TRADEMARKS.md](TRADEMARKS.md). `vendor/` holds changed copies of other people's crates with their
own licences.

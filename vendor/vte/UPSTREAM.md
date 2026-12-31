# vte 0.15.0

From crates.io (alacritty/vte), MIT or Apache-2.0. Changes, each marked "Euklid Editor" in `src/ansi.rs`:

- What to repeat (`CSI b`) is asked of the terminal, and only right after a character was printed, as in xterm.js.
- `CSI e` is told apart from `CSI B`: the margins do not hold it. `CSI ! p` (soft reset), `CSI ? 6 n` and DECRQSS are known.
- The examples, the tests and the pictures are left out.

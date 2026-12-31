alacritty_terminal 0.26.0 from crates.io (Apache-2.0), without its reference tests.

Changed by Euklid Editor, each place marked "Euklid Editor": `Term::input` puts what people see as one sign into one cell
(`join_cluster`), which needs `unicode-segmentation`. After the recordings of xterm.js: a tab leaves no character, moving by
lines keeps to the margins and works in origin mode, inserting or deleting lines goes to the left margin, a line feed ends
the pending wrap, and the modes 47, 1047 and 1048 are known.
Scrolling a region below the top no longer moves a view that is scrolled back (it could go beyond the history and stop the
program).
Copying: a wide character that wrapped is taken from the row below (it was read from the row above, which may not exist), and
a spacer in the first column no longer counts below zero.
After thousands of sequences by chance beside xterm.js 6 (`tools/reference/terminals.py`): `CSI 2 J`, `CSI S` and `CSI M` put
nothing into the history; `CSI J` after a full row keeps its last character; `CSI 1 J` also clears a single row above; what a
cut leaves of a wide character is blank; a sign that becomes wide in the last column moves to the next row; `CSI b` repeats the
whole sign; `CSI e` is not held by the margins; `CSI Z` without a stop goes to the first column; 21 is a double line; any
`l` of the mouse modes ends its reports; `CSI ? 6 l` goes home; each of the two screens has its margins; insert mode shifts the row
the character lands in; `CSI ! p` is known.
Another size (`grid/anew.rs`): lines that wrap anew take the blank rows below them before any goes into the history. On Windows
(`Term::pulls_history` off) the screen changes as the console host's does, which names rows and columns afterwards: nothing comes
back from the history, margins stay, and a row goes on in the next one until a line feed ends it, whatever is erased in it.
Checked on Windows itself with `crates/euklid-term/src/console_tests.rs`.

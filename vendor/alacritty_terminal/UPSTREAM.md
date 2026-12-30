alacritty_terminal 0.26.0 from crates.io (Apache-2.0), without its reference tests.

Changed by Euklid Editor, each place marked "Euklid Editor": `Term::input` puts what people see as one sign into one cell
(`join_cluster`), which needs `unicode-segmentation`. After the recordings of xterm.js: a tab leaves no character, moving by
lines keeps to the margins and works in origin mode, inserting or deleting lines goes to the left margin, a line feed ends
the pending wrap, and the modes 47, 1047 and 1048 are known.
Scrolling a region below the top no longer moves a view that is scrolled back (it could go beyond the history and stop the
program).
Copying: a wide character that wrapped is taken from the row below (it was read from the row above, which may not exist), and
a spacer in the first column no longer counts below zero.

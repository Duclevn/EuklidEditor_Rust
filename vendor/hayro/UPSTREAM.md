# hayro 0.10.0

From crates.io, MIT or Apache-2.0. Changes, each marked "Euklid Editor" in the source:

- A group that is not isolated, at full opacity and without a mask, draws straight onto the page: what it
  holds blends with what lies under it (`src/mask.rs`). Before, a highlight hid its text.
- No line around letters is thinner than a pixel, as in PDFium (`src/path.rs`).
- A line that is closed, or a box without a height, is one line and not two on top of each other, which drew its soft
  edges twice as dark (`src/path.rs`).
- A page whose crop box is empty is not cut to it (`src/lib.rs`).
- The examples and what only they and the tests need are left out of the manifest.

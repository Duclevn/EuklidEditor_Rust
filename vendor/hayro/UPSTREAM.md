# hayro 0.10.0

From crates.io, MIT or Apache-2.0. Changes, each marked "Euklid Editor" in the source:

- A group that is not isolated, at full opacity and without a mask, draws straight onto the page: what it
  holds blends with what lies under it (`src/mask.rs`). Before, a highlight hid its text.
- Letters drawn as outlines of no width get a line of one pixel (`src/path.rs`).
- A page whose crop box is empty is not cut to it (`src/lib.rs`).
- The examples and what only they and the tests need are left out of the manifest.

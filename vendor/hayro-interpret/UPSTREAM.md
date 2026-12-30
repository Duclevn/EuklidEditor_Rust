# hayro-interpret 0.10.0

From crates.io, MIT or Apache-2.0. Changes, each marked "Euklid Editor" in the source:

- Highlight, Underline, StrikeOut, Squiggly, Square, Circle, Ink, Text and FreeText annotations without an appearance of their own are drawn
  as PDFium draws them (`src/interpret/mod.rs`).
- The box of a form may name its upper corner first (`src/x_object/form.rs`).
- An annotation that must not turn with its page stays upright.
- Layers that are only for printing are not shown, and visibility expressions count (`src/ocg.rs`).
- The examples and what only they and the tests need are left out of the manifest.

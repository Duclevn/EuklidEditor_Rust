# stylo_taffy 0.3.0-beta.8

From crates.io (DioxusLabs/blitz), MIT or Apache-2.0. Changes, each marked "Euklid Editor" in the source:

- Lengths end at 10,000,000 pixels and percentages at 1,000,000 %, so that sums of them stay numbers (`src/convert.rs`).
- `HAS_NO_SIZE`: a picture that is not there and has no size takes the width of its words.

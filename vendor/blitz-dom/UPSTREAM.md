# blitz-dom 0.3.0-beta.8

From crates.io (DioxusLabs/blitz), MIT or Apache-2.0. Changes, each marked "Euklid Editor" in the source:

- Tables: borders that collapse are worked out as CSS 2.2 says, for cells, rows, groups, columns and the table; captions;
  widths that cells ask for are wishes, percentages count, and the rest is shared out (`src/layout/table.rs`).
- Inline elements have their margins, borders and padding (`src/text/parley/mod.rs`, `src/layout/inline/build.rs`); tabs in
  text that keeps its white space; `<wbr>`.
- CSS counters and quotes in `::before` and `::after` (`BaseDocument::count`, `src/layout/construct.rs`); more kinds of
  numbers for lists (`src/layout/list.rs`).
- SVG in a page takes its colours and letters from the page's sheets, may use parts of another SVG of the page, and has a
  browser's size where it says none; a hook works out the sheets of an SVG file (`src/node/serialize.rs`, `src/util.rs`,
  `src/layout/`).
- Generic families are the ones a browser on Windows has (`src/text/parley/stylo_to_parley.rs`).
- `:has()` and `:nth-child(… of …)` are read (`src/stylo/prefs.rs`). Sizes that are no number do not reach the line breaker.
- What stands in a table or a row without a cell gets one (`with_cells_for_the_rest`, CSS 2.2, 17.2.1); before, it was
  not shown.
- Tables: the width of a column goes by what it holds, as in Chromium (`src/layout/table_columns.rs`).
- `text-overflow: ellipsis` and `line-clamp`, also by its old name (`src/layout/inline/layout.rs`, `src/util.rs`); `tab-size`.
- Lists: numbers from `start`, `value` and `reversed` as in a browser; the sign of an empty item keeps its line.
- What is not shown does not break a line; percentages of a box in a line go by the width of its container; pictures,
  fields and buttons with something in them are laid out as boxes.
- `util::not_drawn` says what a page asks for that is not drawn; `TextLayout::box_at` finds the box a letter stands for.
- A `<canvas>` is what stands in it, since no script draws on it.
- `::marker` with its own colour and words; the triangle of a `<summary>` as large as in a browser (`src/layout/list.rs`).
- A float among words does not end their line, and one inside of a word that moves to the next line is there once
  (`src/layout/construct.rs`, `src/layout/inline/layout.rs`).
- A caption stands right at its table, `border-spacing` or not; `bordercolor` of old pages.
- Tests, benches and what only they need are left out.

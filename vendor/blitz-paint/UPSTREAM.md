# blitz-paint 0.3.0-beta.8

From crates.io (DioxusLabs/blitz), MIT or Apache-2.0. Changes, each marked "Euklid Editor" in the source:

- The lines of a table whose borders collapse are drawn piece by piece, over its cells; a caption stands outside the
  border and the ground of its table.
- Inline elements have their grounds, pictures and borders, a box for each line they stand on.
- Boxes to tick are blue and grey as a browser has them.
- `paint_element` paints one element by itself, for the HTML that stands inside an SVG.
- Gradients: where colours stand that name no place, or one before the last (`src/gradient.rs`).
- Bevelled borders in the colours of Chromium, letters made bold, signs of lists, fields of forms (`src/render/`), the
  line of a `fieldset` through its title, `…` where text is cut, round corners of an SVG in `<img>`.
- The pictures behind the page (`background-image` of the root or of `<body>`) cover all of it and lie as in the box of the
  root (`draw_paper`); repeated SVG, `space`, `round`, and pictures that go on under the border (`src/render/background.rs`).
  Of many small pieces only those in sight are drawn, instead of none beyond 500.
- Gradients: the angle turns around the middle of the picture, `to` a corner as CSS says, colours before the start and after
  the end, rings that start away from the middle, lengths on screens with a scale.
- Inline elements with `position: relative` are drawn where they are moved to (`src/text/parley.rs`); signs of lists in
  the colour of `::marker`; the bevels of tables; `circle()` in percent and `inset(… round …)` (`src/render/clip_path.rs`).
- Tests are left out.

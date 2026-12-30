# plantuml-core, with changes for Euklid Editor

Upstream: <https://github.com/bjornharrtell/plantuml-rs>, crate `plantuml-core` 0.6.1
(commit `69197218496ff2a21989c3b03604b1ed904936fa`), licence MIT. It is a port of PlantUML by the
PlantUML authors, whose MIT option it uses.

Changed here, each marked "Euklid Editor" in the source:

- `src/dot.rs` is new: diagrams of boxes and links are laid out by `oxidot` (MIT, `vendor/oxidot`) instead of
  `graphviz-pure` (EPL-2.0, whose terms do not go together with this program's GPL). The feature
  `graphviz` is gone.
  It speaks DOT and answers as Graphviz does; links to a row of a box end at the side of the box, and
  `sametail` is kept.
- `src/klimt/font/mod.rs`: `set_measure` lets the program measure words with the fonts that draw them;
  every kind of diagram then uses `HostBounder`.
- `src/klimt/creole/`: `rich.rs` is new and draws tables, `|_` trees, `<code>` and `<&icon>` inside texts;
  `openiconic.txt` holds the icons of Open Iconic (MIT, (c) 2014 Waybury). `body.rs` draws the members of a
  class or an object as `BodyEnhanced1` does.
- `src/svek/`: maps, use cases, the choices and notes of states, separators and alignment in descriptions.
- `src/classdiagram/`, `src/descdiagram/`: `map`, links with `~` and `==`, names of members kept apart from
  their indentation, notes that name their class, `()` in class diagrams, no namespaces in descriptions.
- `src/statediagram/`: arrows with colours. `src/sequencediagram/`: `autonumber stop`, `resume`, `inc`.
  `src/activitydiagram3/`: `equals`.
- As the PlantUML of 1.1.1 (1.2026.9 for a page) has it: no margin around a drawing; nodes, clusters and links go to the
  layout in the order of the source with the distances of Graphviz (`src/sdot.rs`); packages with nothing inside are drawn
  as one box where the source has them (`src/svek/image_empty_package.rs`); entry and exit points of a state stand on its
  frame (`src/svek/frontier.rs`); names that a link is the first to tell, as `(use)`, `[component]` and `:actor:`, have
  their own shape; the letter in a circle of a participant; `<<sdlreceive>>`; `circle` and `()`; hidden arrows of `split`;
  the words of `end fork {or}`; a warning is told once.
- `src/tim/resolver.rs`: the clock is the real one. `src/abel/link.rs`: a length below 1 is no fault of the program.
- `src/regex.rs`: the patterns of the commands are compiled once for the program and not for each thread.
- `src/cucadiagram/json.rs`, `src/svek/image_object.rs`: `json` among classes, objects, components and states; the size of
  a stereotype of an object; the name of a map.
- `src/classdiagram/commands.rs`, `src/svek/image_misc.rs`: an interface as a ring at a class, `I ()- A`.
- `src/activitydiagram3/`: a letter in a circle, `(A)`. `src/sequencediagram/`: the time between two messages,
  `{a} <-> {b} : text`. `src/descdiagram/`: arrows of several colours, the alias of a package in its tab.
- The examples and the tests of Graphviz itself are left out.
- `src/sequencediagram/`, `src/real.rs`: a `par2` whose notes leave no place for each other is laid out like `par`.

The changes were checked against PlantUML 1.2026.9: `crates/euklid-preview/tests/plantuml.rs` compares the
size, the place of every word and the number of shapes of 293 samples with what the preview of 1.1.1 draws.

The changes are, like the rest of Euklid Editor, under GPL-3.0-or-later; the crate itself stays MIT (`LICENSE`).

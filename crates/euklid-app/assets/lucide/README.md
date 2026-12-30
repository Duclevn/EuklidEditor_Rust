# Vendored Lucide Icons

This directory contains only the Workspace icon subset from the upstream Lucide repository, pinned to commit `da3a6102d1eb3995eb3a8c34799b882012f50e05`:

- `arrow-down.svg`, `arrow-up.svg`, `chevron-down.svg`, `chevron-right.svg`, `ellipsis.svg`
- `folder-open.svg`, `folder-tree.svg`, `list-x.svg`
- `play.svg`, `rotate-ccw.svg`, `search.svg`, `sliders-horizontal.svg`, `square.svg`, `terminal.svg`, `x.svg`
- Added for the 2026-10-11 redesign (same pinned commit): `case-sensitive.svg`, `check.svg`, `chevron-up.svg`, `file-plus.svg`, `files.svg`, `folder-plus.svg`, `list-tree.svg`, `maximize-2.svg`, `minimize-2.svg`, `panel-left.svg`, `plus.svg`, `refresh-cw.svg`, `regex.svg`, `replace.svg`, `replace-all.svg`, `settings.svg`, `whole-word.svg`
- Added 2026-10-12 so the Preview toggle reads as Preview (same pinned commit): `eye.svg`
- Added 2026-10-13 for the View only / Edit mode switch (same pinned commit): `pencil.svg`
- Added 2026-10-14 for the Single / Two Columns editor layout toggle (same pinned commit): `columns-2.svg`
- Added 2026-10-15 for the editor tab strip's scroll buttons (same pinned commit): `chevron-left.svg`
- Added 2026-10-15 for the Reset Settings confirmation (same pinned commit): `triangle-alert.svg`
- Added 2026-10-29 for the Terminal's profile icons (same pinned commit): `square-terminal.svg`, `server.svg`, `git-branch.svg`, `code.svg`, `package.svg`, `container.svg`, `cloud.svg`, `database.svg`, `wrench.svg`
- Added 2026-10-29 for bookmarks and Find in selection (same pinned commit): `bookmark.svg` (the gutter glyph), `bookmark-plus.svg` (Bookmark All Matches), `square-dashed-text.svg` (Find in selection; Lucide's former `text-select`)
- Added 2026-10-15 for the Read / Edit mode switch and the Explorer's Collapse Folders button (same pinned commit): `book-open.svg`, `list-collapse.svg`; `chevrons-down-up.svg` was removed then
- The Preview renderer inlines the path data of `table-of-contents`, `zoom-in`, `zoom-out`, `ellipsis` (`viewer/renderer/src/ui/icons.ts`) and `chevron-right` (a CSS mask in `viewer/renderer/src/ui/styles.css`) from the same pinned commit, since 2026-10-15; those SVG files are not vendored here.
- Added 2026-11-02 for the Terminal's placement button (same pinned commit): `panel-bottom.svg`, `panel-right.svg` (they were vendored once before and removed with the Lucide file icons).
- Added 2026-11-02 for the Preview header's Export as PDF button (same pinned commit): `file-down.svg`.
- File-type and folder icons come from the Symbols theme (`third_party/symbols`) since 2026-10-12; the Lucide file/folder glyphs and the `panel-right`/`panel-bottom` toggles were removed then.

The required `LICENSE` is retained unmodified. It includes Lucide's ISC license and the separate MIT notice for Feather-derived icons. `icons/SHA256SUMS.txt` records the vendored SVG hashes. The SVGs are trusted, bundled resources; Workspace uses Qt6 Svg to render them and never fetches icons at runtime.

Lucide is a trademark of its respective owner; this directory does not imply affiliation or endorsement.

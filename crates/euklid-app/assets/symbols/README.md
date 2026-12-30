# Vendored Symbols Icons

This directory contains only the Workspace file-type and folder icon subset from the upstream Symbols icon theme (https://github.com/miguelsolorio/vscode-symbols), pinned to commit `ab3c31d3bf63d29b77db3aaf59ca4aae203eacf6`. The SVGs are copied unmodified from `src/icons/files` and `src/icons/folders`:

- Files: `brackets-purple`, `brackets-yellow`, `c`, `cmake`, `code-orange`, `compressed`, `cplus`, `csharp`, `csv`, `dart`, `database`, `docker`, `document`, `editorconfig`, `exe`, `gear`, `gif`, `git`, `go`, `graphql`, `h`, `http`, `image`, `java`, `js`, `kotlin`, `license`, `lock`, `lua`, `markdown`, `mdx`, `node`, `notebook`, `npm`, `pdf`, `php`, `proto`, `python`, `react`, `react-ts`, `readme`, `ruby`, `rust`, `sass`, `shell`, `svg`, `swift`, `text`, `ts`, `tsconfig`, `vue`, `xml`, `yaml`
- Folders: `folder`, `folder-app`, `folder-assets`, `folder-blue`, `folder-blue-code`, `folder-build`, `folder-components`, `folder-config`, `folder-core`, `folder-database`, `folder-documents`, `folder-fonts`, `folder-github`, `folder-images`, `folder-layout`, `folder-node-modules`, `folder-orange`, `folder-orange-code`, `folder-purple-outline`, `folder-red`, `folder-red-code`, `folder-utils`, `folder-vscode`

The name and extension mapping in `ui/icons/IconRenderer.cpp` follows upstream `src/symbol-icon-theme.json` at the same commit. The `LICENSE` (MIT) is retained unmodified and installed as `licenses/symbols-LICENSE.txt`. `icons/SHA256SUMS.txt` records the vendored SVG hashes. The SVGs are trusted, bundled resources rendered with Qt6 Svg in their upstream colors; Workspace never fetches icons at runtime.

Product and language logos remain trademarks of their respective owners; their use here identifies file types only and does not imply affiliation or endorsement.

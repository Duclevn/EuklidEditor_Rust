#!/bin/sh
# Collections of test documents that other people wrote, for crates/euklid-preview/tests/collections.rs and
# crates/euklid-core/tests/formats.rs.
# They are fetched, not kept here: each has its own licence and some are large.
#   tools/collections.sh DIRECTORY; EUKLID_COLLECTIONS=DIRECTORY cargo test -p euklid-preview --test collections -- --nocapture
set -eu
mkdir -p "$1"; cd "$1"
get() { # name, address, commit
  [ -d "$1" ] || { git init -q "$1"; git -C "$1" remote add origin "$2"; git -C "$1" fetch -q --depth 1 origin "$3"; git -C "$1" checkout -q FETCH_HEAD; }
}
get commonmark-spec https://github.com/commonmark/commonmark-spec 8a5f7646e9f67c3004f023d262b3e6b596afc2ed
get cmark-gfm https://github.com/github/cmark-gfm 7fe8904ee31fa24b772ae565c4908b1394850de6
get yaml-test-suite https://github.com/yaml/yaml-test-suite da267a5c4782e7361e82889e76c0dc7df0e1e870
get jsontestsuite https://github.com/nst/jsontestsuite 1ef36fa01286573e846ac449e8683f8833c5b26a
get libxml2 https://github.com/GNOME/libxml2 83ef3a465137a5cbddd9a41a3f426ffb105d6510
get resvg https://github.com/linebender/resvg d41a95de76ff69987529b0e1d1d04f510a613bb7
get katex https://github.com/KaTeX/katex d727bdd796ca780607ce4a0192d7eb0c8863c08a
get mermaid https://github.com/mermaid-js/mermaid 8816152368322bfe6c617ceeafe4269b9c83e7ee
get plantuml https://github.com/plantuml/plantuml fea90fc6fb66ab6626a8af5faa28c686c5670646
get pdf.js https://github.com/mozilla/pdf.js bfede9ba0d865d3cabd4e5778938c4864e224865

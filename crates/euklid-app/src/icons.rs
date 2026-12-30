//! The file and folder symbols, chosen by name as the original does.
use slint::Image;
use std::collections::HashMap;

include!(concat!(env!("OUT_DIR"), "/symbols.rs"));

#[rustfmt::skip]
fn by_name(n: &str) -> Option<&'static str> {
    Some(match n {
        "readme.md" => "readme",
        "license" | "license.md" | "license.txt" => "license",
        ".gitignore" | ".gitattributes" | ".gitmodules" => "git",
        "dockerfile" => "docker",
        "cmakelists.txt" => "cmake",
        "package.json" | "package-lock.json" => "node",
        "tsconfig.json" => "tsconfig",
        "makefile" | ".env" => "gear",
        ".editorconfig" => "editorconfig",
        ".npmrc" => "npm",
        "requirements.txt" => "python",
        _ => return None,
    })
}

#[rustfmt::skip]
fn by_extension(n: &str) -> Option<&'static str> {
    Some(match n {
        "md" | "markdown" => "markdown",
        "mdx" => "mdx",
        "txt" => "text",
        "json" | "jsonc" | "json5" => "brackets-yellow",
        "yaml" | "yml" => "yaml",
        "toml" | "ini" | "cfg" | "conf" => "gear",
        "xml" => "xml",
        "lock" => "lock",
        "png" | "jpg" | "jpeg" | "bmp" | "webp" | "avif" | "ico" => "image",
        "gif" => "gif",
        "svg" => "svg",
        "pdf" => "pdf",
        "csv" | "tsv" => "csv",
        "sh" | "bash" | "zsh" | "ps1" | "psm1" | "bat" | "cmd" => "shell",
        "c" => "c",
        "h" => "h",
        "cc" | "cpp" | "cxx" | "hh" | "hpp" | "hxx" | "inl" => "cplus",
        "js" | "mjs" | "cjs" => "js",
        "jsx" => "react",
        "ts" => "ts",
        "tsx" => "react-ts",
        "py" => "python",
        "rs" => "rust",
        "go" => "go",
        "java" => "java",
        "kt" => "kotlin",
        "cs" => "csharp",
        "html" | "htm" => "code-orange",
        "css" => "brackets-purple",
        "scss" => "sass",
        "sql" => "database",
        "php" => "php",
        "rb" => "ruby",
        "swift" => "swift",
        "lua" => "lua",
        "cmake" => "cmake",
        "vue" => "vue",
        "dart" => "dart",
        "zip" => "compressed",
        "exe" => "exe",
        "ipynb" => "notebook",
        "graphql" => "graphql",
        "proto" => "proto",
        "http" => "http",
        _ => return None,
    })
}

#[rustfmt::skip]
fn by_folder(n: &str) -> Option<&'static str> {
    Some(match n {
        "src" | "source" => "folder-orange-code",
        "test" | "tests" | "spec" | "specs" | "scripts" => "folder-red-code",
        "doc" | "docs" | "documents" | "documentation" => "folder-documents",
        "build" => "folder-build",
        "dist" | "out" | "public" => "folder-purple-outline",
        ".git" | "api" => "folder-red",
        ".github" => "folder-github",
        ".vscode" => "folder-vscode",
        "node_modules" => "folder-node-modules",
        "assets" | "resources" | "static" => "folder-assets",
        "image" | "images" => "folder-images",
        "config" => "folder-config",
        "util" | "utils" | "utility" | "utilities" | "tools" | "lib" => "folder-utils",
        "app" | "apps" => "folder-app",
        "components" => "folder-components",
        "types" => "folder-blue-code",
        "db" | "data" | "database" | "databases" => "folder-database",
        "font" | "fonts" => "folder-fonts",
        "ui" | "layout" | "layouts" => "folder-layout",
        "core" => "folder-core",
        "server" => "folder-orange",
        "client" => "folder-blue",
        _ => return None,
    })
}

pub fn file_symbol(name: &str) -> &'static str {
    let n = name.to_lowercase();
    by_name(&n).or_else(|| by_extension(n.rsplit_once('.')?.1)).unwrap_or("document")
}
pub fn folder_symbol(name: &str) -> &'static str {
    by_folder(&name.to_lowercase()).unwrap_or("folder")
}

/// Loaded once each.
#[derive(Default)]
pub struct Icons(HashMap<&'static str, Image>);

impl Icons {
    fn get(&mut self, symbol: &'static str) -> Image {
        self.0
            .entry(symbol)
            .or_insert_with(|| {
                let data = SYMBOLS.iter().find(|s| s.0 == symbol).map_or(&b""[..], |s| s.1);
                Image::load_from_svg_data(data).unwrap_or_default()
            })
            .clone()
    }
    pub fn file(&mut self, name: &str) -> Image {
        self.get(file_symbol(name))
    }
    pub fn folder(&mut self, name: &str) -> Image {
        self.get(folder_symbol(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_has_a_picture() {
        for (name, want) in [("README.md", "readme"), ("a.MD", "markdown"), ("x.tar.zip", "compressed"), ("Makefile", "gear"), ("none", "document"), ("a.rs", "rust")] {
            assert_eq!(file_symbol(name), want);
        }
        assert_eq!(folder_symbol("SRC"), "folder-orange-code");
        let source = include_str!("icons.rs");
        for line in source.lines().filter(|l| l.trim_start().starts_with('"') && l.contains("=> \"")) {
            let symbol = line.rsplit('"').nth(1).unwrap();
            assert!(SYMBOLS.iter().any(|s| s.0 == symbol), "{symbol}");
        }
        for (n, data) in SYMBOLS {
            assert!(Image::load_from_svg_data(data).is_ok(), "{n}");
        }
    }
}

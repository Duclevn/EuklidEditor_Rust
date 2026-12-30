//! The file and folder symbols, chosen by name as the original does.
use slint::Image;
use euklid_paint::Color;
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

/// Loaded once for each colour they stand on.
#[derive(Default)]
pub struct Icons {
    kept: HashMap<(&'static str, bool), Image>,
    /// What is behind them in the window and in the side bar.
    window: Color,
    side: Color,
}

fn contrast(a: Color, b: Color) -> f32 {
    let channel = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    let light = |c: Color| 0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b);
    let (x, y) = (light(a), light(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The tones are made for dark panels. On a light one a shape is darkened until it can be told from it; details lighter
/// than 0.8 lie over the shapes and stay.
fn readable(svg: &str, on: Color) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(i) = rest.find('#') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = 1 + rest[1..].bytes().take_while(u8::is_ascii_hexdigit).count();
        match (end == 7).then(|| Color::hex(&rest[..7])).flatten() {
            Some(c) => {
                let (h, s, mut l) = hsl(c);
                let mut now = c;
                while l <= 0.8 && l > 0.0 && contrast(now, on) < 3.0 {
                    l = (l - 0.02).max(0.0);
                    now = from_hsl(h, s, l);
                }
                out.push_str(&format!("#{:02x}{:02x}{:02x}", now.r, now.g, now.b));
            }
            None => out.push_str(&rest[..end]),
        }
        rest = &rest[end..];
    }
    out + rest
}
fn hsl(c: Color) -> (f32, f32, f32) {
    let (r, g, b) = (c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((most + least) / 2.0, most - least);
    if d == 0.0 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if most == r { ((g - b) / d).rem_euclid(6.0) } else if most == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    (h * 60.0, s, l)
}
fn from_hsl(h: f32, s: f32, l: f32) -> Color {
    let part = |n: f32| {
        let k = (n + h / 30.0).rem_euclid(12.0);
        ((l - s * l.min(1.0 - l) * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u8
    };
    Color::rgb(part(0.0), part(8.0), part(4.0))
}

impl Icons {
    pub fn stand_on(&mut self, window: Color, side: Color) {
        if (window, side) != (self.window, self.side) {
            (self.window, self.side) = (window, side);
            self.kept.clear();
        }
    }
    fn get(&mut self, symbol: &'static str, side: bool) -> Image {
        let on = if side { self.side } else { self.window };
        self.kept
            .entry((symbol, side))
            .or_insert_with(|| {
                let data = SYMBOLS.iter().find(|s| s.0 == symbol).map_or(&b""[..], |s| s.1);
                if contrast(on, Color::BLACK) > contrast(on, Color::WHITE) {
                    let svg = readable(&String::from_utf8_lossy(data), on);
                    return Image::load_from_svg_data(svg.as_bytes()).unwrap_or_default();
                }
                Image::load_from_svg_data(data).unwrap_or_default()
            })
            .clone()
    }
    pub fn file(&mut self, name: &str) -> Image {
        self.get(file_symbol(name), false)
    }
    pub fn folder(&mut self, name: &str) -> Image {
        self.get(folder_symbol(name), false)
    }
    /// For the side bar.
    pub fn side_file(&mut self, name: &str) -> Image {
        self.get(file_symbol(name), true)
    }
    pub fn side_folder(&mut self, name: &str) -> Image {
        self.get(folder_symbol(name), true)
    }
    /// The sign of a document that is read; one color, for the window to give it.
    pub fn reader(&mut self) -> Image {
        self.kept
            .entry(("reader", false))
            .or_insert_with(|| Image::load_from_svg_data(include_bytes!("../assets/app/reader.svg")).unwrap_or_default())
            .clone()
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

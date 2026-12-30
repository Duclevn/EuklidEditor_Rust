//! Coding agents in a terminal tab: which one runs there, how it is started, and what "Add to Agent" writes at its prompt.
//! Euklid Editor ships none; these are the user's own programs.
use super::typing::shown_path;

/// A program that a tab's shell started. The command line is read for script hosts only.
#[derive(Clone, Debug, Default)]
pub struct Program {
    pub image: String,
    pub command_line: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Style {
    /// `@path#L5-9`, what Claude Code writes itself.
    Claude,
    /// `@path (lines 5-9)`: the file named after `@` is attached.
    AtPath,
    /// `path:5-9`.
    Plain,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Agent {
    pub title: &'static str,
    /// The command, which is also the name of its own program.
    pub command: &'static str,
    /// Found in the command line of node and the like when they run this agent.
    marks: &'static [&'static str],
    style: Style,
}

pub const AGENTS: [Agent; 6] = [
    Agent { title: "Claude Code", command: "claude", marks: &["@anthropic-ai/claude-code"], style: Style::Claude },
    Agent { title: "Codex", command: "codex", marks: &["@openai/codex"], style: Style::Plain },
    Agent { title: "opencode", command: "opencode", marks: &["opencode-ai", "@opencode/cli"], style: Style::AtPath },
    Agent { title: "Copilot CLI", command: "copilot", marks: &["@github/copilot"], style: Style::AtPath },
    Agent { title: "Gemini CLI", command: "gemini", marks: &["@google/gemini-cli"], style: Style::AtPath },
    Agent { title: "Pi", command: "pi", marks: &["pi-coding-agent", "/.pi/agent/bin/pi-launcher.js"], style: Style::AtPath },
];

fn base_name(image: &str) -> String {
    let n = image.rsplit(['/', '\\']).next().unwrap_or("").to_lowercase();
    n.strip_suffix(".exe").map(str::to_owned).unwrap_or(n)
}
/// Programs whose command line names the program they run.
pub fn is_script_host(image: &str) -> bool {
    ["node", "bun", "deno", "python", "python3", "pythonw"].contains(&base_name(image).as_str())
}

/// The first agent in the order given: an agent that runs another one as a tool is still the one at the prompt.
pub fn detect(programs: &[Program]) -> Option<&'static Agent> {
    programs.iter().find_map(|p| {
        let name = base_name(&p.image);
        if !is_script_host(&name) {
            return AGENTS.iter().find(|a| a.command == name);
        }
        let line = p.command_line.replace('\\', "/").to_lowercase();
        AGENTS.iter().find(|a| a.marks.iter().any(|m| line.contains(m)))
    })
}

impl Agent {
    /// A file, or lines of it (from 1; 0 for none), relative to the folder the agent runs in.
    pub fn reference(&self, path: &str, folder: &str, first: usize, last: usize) -> Option<String> {
        if path.is_empty() || path.contains('"') || path.chars().any(|c| c.is_ascii_control()) {
            return None;
        }
        let mut name = shown_path(path, folder);
        if name.contains(' ') {
            name = format!("\"{name}\"");
        }
        let range = if last > first { format!("{first}-{last}") } else { first.to_string() };
        Some(match (self.style, first > 0) {
            (Style::Claude, true) => format!("@{name}#L{range} "),
            (Style::Plain, true) => format!("{name}:{range} "),
            (Style::Plain, false) => format!("{name} "),
            (Style::AtPath, true) => format!("@{name} ({} {range}) ", if last > first { "lines" } else { "line" }),
            (_, false) => format!("@{name} "),
        })
    }
}

const LARGEST_QUOTE: usize = 64 * 1024;

/// A text that is not on disk as it is shown, in a block that says where it is from. `None` for blank text and for too much.
pub fn quoted(source: &str, text: &str, language: &str) -> Option<String> {
    if text.trim().is_empty() || text.len() > LARGEST_QUOTE {
        return None;
    }
    let mut body = text.replace("\r\n", "\n").replace('\r', "\n");
    if !body.ends_with('\n') {
        body.push('\n');
    }
    // Longer than any in the text, so that the text can't close it.
    let longest = body.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat((longest + 1).max(3));
    let language = if language.len() <= 32 && language.chars().all(|c| c.is_ascii_alphanumeric() || "_+#.-".contains(c)) { language } else { "" };
    let from = source.trim();
    let from = if from.is_empty() || from.chars().any(|c| c.is_control()) { String::new() } else { format!("From {from}:\n") };
    Some(format!("{from}{fence}{language}\n{body}{fence}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects() {
        let title = |list: &[(&str, &str)]| {
            let l: Vec<Program> = list.iter().map(|(i, c)| Program { image: i.to_string(), command_line: c.to_string() }).collect();
            detect(&l).map_or("", |a| a.title)
        };
        assert_eq!(title(&[("claude.exe", "")]), "Claude Code");
        assert_eq!(title(&[(r"C:\Programs\OpenAI\Codex\bin\CODEX.EXE", "")]), "Codex");
        assert_eq!(title(&[("node.exe", r#""C:\nodejs\node.exe" "C:\npm\node_modules\@google\gemini-cli\bundle\gemini.js""#)]), "Gemini CLI");
        assert_eq!(title(&[("node", "node /home/a/.pi/agent/bin/pi-launcher.js")]), "Pi");
        assert_eq!(title(&[("claude.exe", ""), ("codex.exe", "")]), "Claude Code");
        assert_eq!(title(&[("node.exe", "node server.js"), ("git.exe", "")]), "");
        assert_eq!(title(&[("claude-helper.exe", ""), ("notepad.exe", "notepad @anthropic-ai/claude-code")]), "");
    }

    #[test]
    fn references() {
        let [claude, codex, .., gemini, _] = &AGENTS;
        let root = "C:/Work/App";
        let r = |a: &Agent, p: &str, f, l| a.reference(p, root, f, l).unwrap();
        assert_eq!(r(claude, "c:\\work\\app\\src\\main.cpp", 12, 12), "@src/main.cpp#L12 ");
        assert_eq!(r(claude, "C:/Work/App/src/main.cpp", 12, 40), "@src/main.cpp#L12-40 ");
        assert_eq!(r(claude, "C:/Work/App/src", 0, 0), "@src ");
        assert_eq!(r(claude, "C:/Work/AppX/a.md", 0, 0), "@C:/Work/AppX/a.md ");
        assert_eq!(r(claude, "C:/Work/App/my notes.md", 0, 0), "@\"my notes.md\" ");
        assert_eq!(r(codex, "C:/Work/App/src/main.cpp", 3, 9), "src/main.cpp:3-9 ");
        assert_eq!(r(codex, "C:/Work/App/src/main.cpp", 0, 0), "src/main.cpp ");
        assert_eq!(r(gemini, "C:/Work/App/src/main.cpp", 3, 9), "@src/main.cpp (lines 3-9) ");
        assert_eq!(r(gemini, "C:/Work/App/src/main.cpp", 4, 4), "@src/main.cpp (line 4) ");
        assert_eq!(claude.reference("C:/a\nb.md", root, 0, 0), None);
    }

    #[test]
    fn quotes() {
        assert_eq!(quoted("a.ts, line 3", "let a = 1;\r\nlet b;", "typescript").unwrap(), "From a.ts, line 3:\n```typescript\nlet a = 1;\nlet b;\n```\n");
        assert!(quoted("U", "```js\nx\n```", "").unwrap().starts_with("From U:\n````\n"));
        assert!(quoted("x", "  \n ", "").is_none() && quoted("x", &"a".repeat(LARGEST_QUOTE + 1), "").is_none());
        assert!(!quoted("x", "a", "bad lang!").unwrap().contains("bad"));
    }
}

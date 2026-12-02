//! Extracting Glass code blocks from Markdown, for the doc-snippet tests
//! (PROMPT.md §9.2 engineering rules) and other tools that check docs.

/// A fenced code block tagged `glass` or `glass-outline`.
#[derive(Clone, Debug)]
pub struct DocBlock {
    /// `glass` or `glass-outline`.
    pub tag: String,
    /// 1-based line of the first code line in the Markdown file.
    pub line: usize,
    /// The code, with the fence's indentation removed.
    pub code: String,
}

impl DocBlock {
    /// True for ```` ```glass-outline ```` blocks, which parse in
    /// declaration-only mode.
    pub fn is_outline(&self) -> bool {
        self.tag == "glass-outline"
    }
}

/// Finds every ```` ```glass ```` and ```` ```glass-outline ```` block in
/// `markdown`, including fences indented inside list items.
pub fn extract(markdown: &str) -> Vec<DocBlock> {
    let lines: Vec<&str> = markdown.lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let indent = line.len() - line.trim_start().len();
        let trimmed = line.trim();
        if let Some(tag) = trimmed.strip_prefix("```") {
            let tag = tag.trim();
            if tag == "glass" || tag == "glass-outline" {
                let mut code = Vec::new();
                let mut j = i + 1;
                while j < lines.len() && lines[j].trim() != "```" {
                    let l = lines[j];
                    let strip = l.len() - l.trim_start().len();
                    code.push(if strip >= indent { &l[indent..] } else { l.trim_start() });
                    j += 1;
                }
                let mut text = code.join("\n");
                text.push('\n');
                out.push(DocBlock { tag: tag.to_string(), line: i + 2, code: text });
                i = j + 1;
                continue;
            }
            // Skip other fenced blocks entirely.
            let mut j = i + 1;
            while j < lines.len() && lines[j].trim() != "```" {
                j += 1;
            }
            i = j + 1;
            continue;
        }
        i += 1;
    }
    out
}

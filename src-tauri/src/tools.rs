//! Native Rust document & file tools for Phantom:
//! - `write_file` / `read_file`: create, append, and read `.md`, `.txt`, `.html`, `.csv`, `.json`, etc.
//! - `create_docx`: pure-Rust OOXML `.docx` generator (styled cover page, headings, bold/italic,
//!   lists, blockquotes, code blocks, styled tables, page breaks) - supports compiling long `.md`
//!   manuscripts (`source_md`) into a formatted Word document in milliseconds.
//! - `create_pdf`: styled publication HTML -> PDF via headless Edge/Chrome (`--print-to-pdf`).
//! - `open_file`: opens any generated file in its default OS application (`ShellExecuteW`).

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Default output folder for relative paths: `%USERPROFILE%\Desktop\PhantomOutput`.
pub fn default_output_dir() -> PathBuf {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let desktop = PathBuf::from(&profile).join("Desktop");
        if desktop.is_dir() {
            return desktop.join("PhantomOutput");
        }
        return PathBuf::from(profile).join("PhantomOutput");
    }
    if let Ok(home) = std::env::var("HOME") {
        let desktop = PathBuf::from(&home).join("Desktop");
        if desktop.is_dir() {
            return desktop.join("PhantomOutput");
        }
        return PathBuf::from(home).join("PhantomOutput");
    }
    crate::project_root().join("output")
}

/// Resolve a user/LLM-supplied file path cleanly:
/// - Absolute paths are respected as-is.
/// - `~/...` expands to `%USERPROFILE%` (or `$HOME`).
/// - `Desktop/...`, `Documents/...`, `Downloads/...` resolve under `%USERPROFILE%`.
/// - Relative filenames/paths resolve inside `%USERPROFILE%\Desktop\PhantomOutput\`.
pub fn resolve_path(raw: &str, enforce_ext: Option<&str>) -> Result<PathBuf, String> {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'');
    if trimmed.is_empty() {
        return Err("File path cannot be empty".into());
    }

    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .map(PathBuf::from)
        .ok();

    // Expand literal %USERPROFILE% if an LLM passes an unexpanded Windows env variable
    let expanded = if let Some(h) = &home {
        trimmed
            .replace("%USERPROFILE%", &h.to_string_lossy())
            .replace("%userprofile%", &h.to_string_lossy())
    } else {
        trimmed.to_string()
    };
    let trimmed = expanded.as_str();

    let mut path = if trimmed == "~" {
        home.unwrap_or_else(default_output_dir)
    } else if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
    {
        home.unwrap_or_else(default_output_dir).join(rest)
    } else {
        let p = PathBuf::from(trimmed);
        if p.is_absolute() {
            p
        } else {
            let lower = trimmed.to_ascii_lowercase();
            let is_user_known_dir = [
                "desktop",
                "documents",
                "downloads",
                "pictures",
                "music",
                "videos",
            ]
            .iter()
            .any(|&d| {
                lower == d
                    || lower.starts_with(&format!("{d}/"))
                    || lower.starts_with(&format!("{d}\\"))
            });
            if is_user_known_dir {
                home.unwrap_or_else(default_output_dir).join(trimmed)
            } else {
                default_output_dir().join(trimmed)
            }
        }
    };

    if let Some(ext) = enforce_ext {
        let want = ext.trim_start_matches('.').to_ascii_lowercase();
        let has_ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case(&want))
            .unwrap_or(false);
        if !has_ext {
            let mut file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| format!("document.{want}"));
            file_name.push('.');
            file_name.push_str(&want);
            path.set_file_name(file_name);
        }
    }

    Ok(path)
}

fn ensure_parent_dir(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating directory {}: {e}", parent.display()))?;
        }
    }
    Ok(())
}

/// Write or append UTF-8 text to a local file (`.md`, `.txt`, `.html`, `.csv`, `.json`, etc.).
pub fn write_file(path: &str, content: &str, append: bool) -> Result<String, String> {
    let resolved = resolve_path(path, None)?;
    ensure_parent_dir(&resolved)?;

    if append {
        let needs_leading_sep = if resolved.is_file() {
            fs::read_to_string(&resolved)
                .map(|existing| !existing.is_empty() && !existing.ends_with("\n\n"))
                .unwrap_or(false)
        } else {
            false
        };
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&resolved)
            .map_err(|e| format!("Failed opening {} for append: {e}", resolved.display()))?;
        if needs_leading_sep && !content.starts_with('\n') {
            f.write_all(b"\n\n")
                .map_err(|e| format!("Failed writing separator: {e}"))?;
        }
        f.write_all(content.as_bytes())
            .map_err(|e| format!("Failed appending to {}: {e}", resolved.display()))?;
    } else {
        fs::write(&resolved, content)
            .map_err(|e| format!("Failed writing {}: {e}", resolved.display()))?;
    }

    let full = fs::read_to_string(&resolved).unwrap_or_default();
    let total_bytes = full.len();
    let total_words = full.split_whitespace().count();
    let est_pages = ((total_words as f64) / 350.0).max(1.0);
    let mode = if append { "Appended" } else { "Wrote" };
    Ok(format!(
        "{mode} {} bytes -> {} (total: {} bytes, {} words, ~{:.1} pages)",
        content.len(),
        resolved.display(),
        total_bytes,
        total_words,
        est_pages
    ))
}

/// Read UTF-8 text from a local file (bounded by `max_chars`).
pub fn read_file(path: &str, max_chars: usize) -> Result<String, String> {
    let resolved = resolve_path(path, None)?;
    let content = fs::read_to_string(&resolved)
        .map_err(|e| format!("Failed reading {}: {e}", resolved.display()))?;
    let words = content.split_whitespace().count();
    let limit = max_chars.clamp(200, 20_000);
    let total_chars = content.chars().count();
    let body = if total_chars > limit {
        let clipped: String = content.chars().take(limit).collect();
        format!(
            "{clipped}\n... [truncated: showing {limit} of {total_chars} chars]"
        )
    } else {
        content
    };
    Ok(format!(
        "[File: {} | {} chars | {} words]\n{}",
        resolved.display(),
        total_chars,
        words,
        body
    ))
}

/// Open a local file in its default OS application (e.g. Microsoft Word for `.docx`, Edge for `.pdf`).
pub fn open_file(path: &str) -> Result<String, String> {
    let resolved = resolve_path(path, None)?;
    if !resolved.exists() {
        return Err(format!("File does not exist: {}", resolved.display()));
    }

    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let verb: Vec<u16> = "open\0".encode_utf16().collect();
        let target: Vec<u16> = format!("{}\0", resolved.display()).encode_utf16().collect();
        let hinst = unsafe {
            ShellExecuteW(
                None,
                PCWSTR(verb.as_ptr()),
                PCWSTR(target.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if (hinst.0 as isize) <= 32 {
            return Err(format!(
                "ShellExecuteW failed (code {}) opening {}",
                hinst.0 as isize,
                resolved.display()
            ));
        }
    }

    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(&resolved)
            .spawn()
            .map_err(|e| format!("Failed opening {}: {e}", resolved.display()))?;
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(&resolved)
            .spawn()
            .map_err(|e| format!("Failed opening {}: {e}", resolved.display()))?;
    }

    Ok(format!("Opened {}", resolved.display()))
}

// ===========================================================================
// Lightweight Markdown AST (shared by `.docx` OOXML and `.pdf` HTML builders)
// ===========================================================================

#[derive(Debug, Clone)]
enum Block {
    Heading { level: u8, text: String },
    Paragraph(String),
    BulletItem { indent: usize, text: String },
    NumberedItem { number: String, indent: usize, text: String },
    Blockquote(String),
    CodeBlock { code: String },
    Table { headers: Vec<String>, rows: Vec<Vec<String>> },
    HorizontalRule,
    PageBreak,
}

#[derive(Debug, Clone)]
struct InlineRun {
    text: String,
    bold: bool,
    italic: bool,
    code: bool,
}

fn is_table_separator(line: &str) -> bool {
    let trimmed = line.trim();
    if !trimmed.contains('-') || !trimmed.contains('|') {
        return false;
    }
    trimmed
        .chars()
        .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
}

fn split_table_row(line: &str) -> Vec<String> {
    let mut s = line.trim();
    if let Some(rest) = s.strip_prefix('|') {
        s = rest;
    }
    if let Some(rest) = s.strip_suffix('|') {
        s = rest;
    }
    s.split('|').map(|c| c.trim().to_string()).collect()
}

fn parse_numbered_prefix(trimmed: &str) -> Option<(String, &str)> {
    let bytes = trimmed.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 || i + 1 >= bytes.len() {
        return None;
    }
    if (bytes[i] == b'.' || bytes[i] == b')') && bytes[i + 1] == b' ' {
        return Some((trimmed[..=i].to_string(), trimmed[i + 2..].trim()));
    }
    None
}

fn parse_markdown(md: &str) -> Vec<Block> {
    let lines: Vec<&str> = md.lines().collect();
    let mut blocks = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        let raw = lines[i];
        let trimmed = raw.trim();

        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        // Explicit page break markers
        if trimmed.eq_ignore_ascii_case("<!-- pagebreak -->")
            || trimmed.eq_ignore_ascii_case("\\pagebreak")
            || trimmed.eq_ignore_ascii_case("[[pagebreak]]")
            || trimmed == "===PAGEBREAK==="
        {
            blocks.push(Block::PageBreak);
            i += 1;
            continue;
        }

        // Fenced code block
        if trimmed.starts_with("```") {
            let mut code_lines = Vec::new();
            i += 1;
            while i < lines.len() {
                if lines[i].trim().starts_with("```") {
                    i += 1;
                    break;
                }
                code_lines.push(lines[i]);
                i += 1;
            }
            blocks.push(Block::CodeBlock {
                code: code_lines.join("\n"),
            });
            continue;
        }

        // Horizontal rule
        if (trimmed.len() >= 3 && trimmed.chars().all(|c| c == '-' || c == ' ') && trimmed.contains("---"))
            || (trimmed.len() >= 3 && trimmed.chars().all(|c| c == '*' || c == ' ') && trimmed.contains("***"))
            || (trimmed.len() >= 3 && trimmed.chars().all(|c| c == '_' || c == ' ') && trimmed.contains("___"))
        {
            blocks.push(Block::HorizontalRule);
            i += 1;
            continue;
        }

        // Headings (# .. ####)
        if let Some(level) = heading_level(trimmed) {
            let text = trimmed[level as usize..].trim().trim_end_matches('#').trim().to_string();
            blocks.push(Block::Heading { level, text });
            i += 1;
            continue;
        }

        // Markdown Table (header row + separator row)
        if trimmed.contains('|') && i + 1 < lines.len() && is_table_separator(lines[i + 1]) {
            let headers = split_table_row(trimmed);
            i += 2;
            let mut rows = Vec::new();
            while i < lines.len() {
                let r = lines[i].trim();
                if r.is_empty() || !r.contains('|') {
                    break;
                }
                rows.push(split_table_row(r));
                i += 1;
            }
            blocks.push(Block::Table { headers, rows });
            continue;
        }

        // Blockquote
        if trimmed.starts_with('>') {
            let mut q_lines = Vec::new();
            while i < lines.len() {
                let t = lines[i].trim();
                if let Some(rest) = t.strip_prefix('>') {
                    q_lines.push(rest.trim());
                    i += 1;
                } else {
                    break;
                }
            }
            blocks.push(Block::Blockquote(q_lines.join(" ")));
            continue;
        }

        // Bullet list item
        let leading_spaces = raw.chars().take_while(|c| *c == ' ' || *c == '\t').count();
        let indent = leading_spaces / 2;
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("• "))
        {
            blocks.push(Block::BulletItem {
                indent,
                text: rest.trim().to_string(),
            });
            i += 1;
            continue;
        }

        // Numbered list item
        if let Some((number, rest)) = parse_numbered_prefix(trimmed) {
            blocks.push(Block::NumberedItem {
                number,
                indent,
                text: rest.to_string(),
            });
            i += 1;
            continue;
        }

        // Paragraph (group consecutive plain lines)
        let mut p_lines = vec![trimmed.to_string()];
        i += 1;
        while i < lines.len() {
            let next_raw = lines[i];
            let next = next_raw.trim();
            if next.is_empty()
                || next.starts_with('#')
                || next.starts_with('>')
                || next.starts_with("```")
                || next.starts_with("- ")
                || next.starts_with("* ")
                || next.starts_with("• ")
                || next.eq_ignore_ascii_case("<!-- pagebreak -->")
                || next.eq_ignore_ascii_case("\\pagebreak")
                || parse_numbered_prefix(next).is_some()
                || (next.contains('|') && i + 1 < lines.len() && is_table_separator(lines[i + 1]))
            {
                break;
            }
            p_lines.push(next.to_string());
            i += 1;
        }
        blocks.push(Block::Paragraph(p_lines.join(" ")));
    }

    blocks
}

fn heading_level(trimmed: &str) -> Option<u8> {
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) && trimmed.as_bytes().get(hashes) == Some(&b' ') {
        Some((hashes as u8).min(4))
    } else {
        None
    }
}

/// Parse inline Markdown spans: `***bold italic***`, `**bold**`, `*italic*`, `` `code` ``.
fn parse_inline(text: &str) -> Vec<InlineRun> {
    let mut runs: Vec<InlineRun> = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut i = 0;
    let mut buf = String::new();

    let flush = |buf: &mut String, runs: &mut Vec<InlineRun>| {
        if !buf.is_empty() {
            runs.push(InlineRun {
                text: std::mem::take(buf),
                bold: false,
                italic: false,
                code: false,
            });
        }
    };

    while i < n {
        // Inline code: `...`
        if chars[i] == '`' {
            if let Some(end) = (i + 1..n).find(|&j| chars[j] == '`') {
                flush(&mut buf, &mut runs);
                let inner: String = chars[i + 1..end].iter().collect();
                runs.push(InlineRun {
                    text: inner,
                    bold: false,
                    italic: false,
                    code: true,
                });
                i = end + 1;
                continue;
            }
        }

        // Bold + Italic: ***...***
        if i + 2 < n && chars[i] == '*' && chars[i + 1] == '*' && chars[i + 2] == '*' {
            if let Some(end) = (i + 3..n.saturating_sub(2))
                .find(|&j| chars[j] == '*' && chars[j + 1] == '*' && chars[j + 2] == '*')
            {
                flush(&mut buf, &mut runs);
                let inner: String = chars[i + 3..end].iter().collect();
                runs.push(InlineRun {
                    text: inner,
                    bold: true,
                    italic: true,
                    code: false,
                });
                i = end + 3;
                continue;
            }
        }

        // Bold: **...**
        if i + 1 < n && chars[i] == '*' && chars[i + 1] == '*' {
            if let Some(end) = (i + 2..n.saturating_sub(1))
                .find(|&j| chars[j] == '*' && chars[j + 1] == '*')
            {
                flush(&mut buf, &mut runs);
                let inner: String = chars[i + 2..end].iter().collect();
                runs.push(InlineRun {
                    text: inner,
                    bold: true,
                    italic: false,
                    code: false,
                });
                i = end + 2;
                continue;
            }
        }

        // Italic: *...*
        if chars[i] == '*' && i + 1 < n && chars[i + 1] != ' ' {
            if let Some(end) = (i + 1..n).find(|&j| chars[j] == '*') {
                flush(&mut buf, &mut runs);
                let inner: String = chars[i + 1..end].iter().collect();
                runs.push(InlineRun {
                    text: inner,
                    bold: false,
                    italic: true,
                    code: false,
                });
                i = end + 1;
                continue;
            }
        }

        buf.push(chars[i]);
        i += 1;
    }

    flush(&mut buf, &mut runs);
    runs
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // Strip illegal XML 1.0 control characters
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

fn load_markdown_input(markdown: Option<&str>, source_md: Option<&str>) -> Result<String, String> {
    if let Some(src) = source_md.map(str::trim).filter(|s| !s.is_empty()) {
        let p = resolve_path(src, None)?;
        let content = fs::read_to_string(&p)
            .map_err(|e| format!("Failed reading source_md {}: {e}", p.display()))?;
        if !content.trim().is_empty() {
            return Ok(content);
        }
    }
    if let Some(md) = markdown {
        if !md.trim().is_empty() {
            return Ok(md.to_string());
        }
    }
    Err("Provide either non-empty `markdown` or `source_md` path".into())
}

// ===========================================================================
// Native Word (.docx) OOXML Generator
// ===========================================================================

const CONTENT_TYPES_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
  <Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
</Types>"#;

const ROOT_RELS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

const DOC_RELS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>"#;

const STYLES_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:docDefaults>
    <w:rPrDefault>
      <w:rPr>
        <w:rFonts w:ascii="Segoe UI" w:hAnsi="Segoe UI" w:cs="Segoe UI"/>
        <w:color w:val="1E293B"/>
        <w:sz w:val="22"/>
        <w:szCs w:val="22"/>
      </w:rPr>
    </w:rPrDefault>
    <w:pPrDefault>
      <w:pPr>
        <w:spacing w:after="160" w:line="276" w:lineRule="auto"/>
      </w:pPr>
    </w:pPrDefault>
  </w:docDefaults>
  <w:style w:type="paragraph" w:default="1" w:styleId="Normal">
    <w:name w:val="Normal"/>
    <w:qFormat/>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Heading1">
    <w:name w:val="heading 1"/>
    <w:basedOn w:val="Normal"/>
    <w:next w:val="Normal"/>
    <w:qFormat/>
    <w:pPr>
      <w:keepNext/>
      <w:spacing w:before="320" w:after="140"/>
      <w:pBdr>
        <w:bottom w:val="single" w:sz="8" w:space="6" w:color="6366F1"/>
      </w:pBdr>
    </w:pPr>
    <w:rPr>
      <w:b/>
      <w:color w:val="1E1B4B"/>
      <w:sz w:val="36"/>
      <w:szCs w:val="36"/>
    </w:rPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Heading2">
    <w:name w:val="heading 2"/>
    <w:basedOn w:val="Normal"/>
    <w:next w:val="Normal"/>
    <w:qFormat/>
    <w:pPr>
      <w:keepNext/>
      <w:spacing w:before="260" w:after="100"/>
    </w:pPr>
    <w:rPr>
      <w:b/>
      <w:color w:val="312E81"/>
      <w:sz w:val="28"/>
      <w:szCs w:val="28"/>
    </w:rPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Heading3">
    <w:name w:val="heading 3"/>
    <w:basedOn w:val="Normal"/>
    <w:next w:val="Normal"/>
    <w:qFormat/>
    <w:pPr>
      <w:keepNext/>
      <w:spacing w:before="200" w:after="80"/>
    </w:pPr>
    <w:rPr>
      <w:b/>
      <w:color w:val="4338CA"/>
      <w:sz w:val="24"/>
      <w:szCs w:val="24"/>
    </w:rPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Heading4">
    <w:name w:val="heading 4"/>
    <w:basedOn w:val="Normal"/>
    <w:next w:val="Normal"/>
    <w:qFormat/>
    <w:pPr>
      <w:keepNext/>
      <w:spacing w:before="160" w:after="60"/>
    </w:pPr>
    <w:rPr>
      <w:b/>
      <w:i/>
      <w:color w:val="475569"/>
      <w:sz w:val="22"/>
      <w:szCs w:val="22"/>
    </w:rPr>
  </w:style>
</w:styles>"#;

fn render_docx_runs(text: &str, force_bold: bool, color_hex: Option<&str>, sz: Option<u32>) -> String {
    let mut out = String::new();
    for run in parse_inline(text) {
        let mut rpr = String::new();
        if run.bold || force_bold {
            rpr.push_str("<w:b/>");
        }
        if run.italic {
            rpr.push_str("<w:i/>");
        }
        if run.code {
            rpr.push_str(r#"<w:rFonts w:ascii="Consolas" w:hAnsi="Consolas"/>"#);
            rpr.push_str(r#"<w:shd w:val="clear" w:color="auto" w:fill="F1F5F9"/>"#);
            rpr.push_str(r#"<w:color w:val="0F172A"/>"#);
            rpr.push_str(r#"<w:sz w:val="20"/>"#);
        } else {
            if let Some(c) = color_hex {
                rpr.push_str(&format!(r#"<w:color w:val="{c}"/>"#));
            }
            if let Some(s) = sz {
                rpr.push_str(&format!(r#"<w:sz w:val="{s}"/><w:szCs w:val="{s}"/>"#));
            }
        }
        out.push_str("<w:r>");
        if !rpr.is_empty() {
            out.push_str("<w:rPr>");
            out.push_str(&rpr);
            out.push_str("</w:rPr>");
        }
        out.push_str(r#"<w:t xml:space="preserve">"#);
        out.push_str(&xml_escape(&run.text));
        out.push_str("</w:t></w:r>");
    }
    out
}

fn build_document_xml(
    title: Option<&str>,
    subtitle: Option<&str>,
    author: Option<&str>,
    blocks: &[Block],
    chapter_page_breaks: bool,
) -> String {
    let mut body = String::with_capacity(blocks.len() * 256);

    // Optional Cover Page
    if let Some(t) = title.map(str::trim).filter(|s| !s.is_empty()) {
        // Top spacer
        body.push_str(r#"<w:p><w:pPr><w:spacing w:before="2200" w:after="240"/><w:pBdr><w:bottom w:val="single" w:sz="24" w:space="12" w:color="6366F1"/></w:pBdr></w:pPr>"#);
        body.push_str(&format!(
            r#"<w:r><w:rPr><w:b/><w:color w:val="1E1B4B"/><w:sz w:val="64"/><w:szCs w:val="64"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
            xml_escape(t)
        ));

        if let Some(sub) = subtitle.map(str::trim).filter(|s| !s.is_empty()) {
            body.push_str(r#"<w:p><w:pPr><w:spacing w:before="120" w:after="400"/></w:pPr>"#);
            body.push_str(&format!(
                r#"<w:r><w:rPr><w:color w:val="475569"/><w:sz w:val="30"/><w:szCs w:val="30"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                xml_escape(sub)
            ));
        }

        if let Some(auth) = author.map(str::trim).filter(|s| !s.is_empty()) {
            body.push_str(r#"<w:p><w:pPr><w:spacing w:before="1800" w:after="120"/></w:pPr>"#);
            body.push_str(&format!(
                r#"<w:r><w:rPr><w:b/><w:color w:val="334155"/><w:sz w:val="24"/><w:szCs w:val="24"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                xml_escape(auth)
            ));
        }

        // Cover page break
        body.push_str(r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#);
    }

    let h1_count = blocks
        .iter()
        .filter(|b| matches!(b, Block::Heading { level: 1, .. }))
        .count();
    let auto_break_h1 = chapter_page_breaks && h1_count >= 2;
    let mut seen_h1 = 0usize;

    for block in blocks {
        match block {
            Block::Heading { level, text } => {
                let style = match level {
                    1 => "Heading1",
                    2 => "Heading2",
                    3 => "Heading3",
                    _ => "Heading4",
                };
                let page_break = if *level == 1 {
                    seen_h1 += 1;
                    auto_break_h1 && seen_h1 > 1
                } else {
                    false
                };
                body.push_str("<w:p><w:pPr>");
                body.push_str(&format!(r#"<w:pStyle w:val="{style}"/>"#));
                if page_break {
                    body.push_str("<w:pageBreakBefore/>");
                }
                body.push_str("</w:pPr>");
                body.push_str(&render_docx_runs(text, false, None, None));
                body.push_str("</w:p>");
            }
            Block::Paragraph(text) => {
                body.push_str("<w:p>");
                body.push_str(&render_docx_runs(text, false, None, None));
                body.push_str("</w:p>");
            }
            Block::BulletItem { indent, text } => {
                let left = 540 + (*indent as u32).min(4) * 360;
                body.push_str(&format!(
                    r#"<w:p><w:pPr><w:spacing w:after="100"/><w:ind w:left="{left}" w:hanging="260"/></w:pPr>"#
                ));
                body.push_str(
                    r#"<w:r><w:rPr><w:b/><w:color w:val="6366F1"/></w:rPr><w:t xml:space="preserve">•  </w:t></w:r>"#,
                );
                body.push_str(&render_docx_runs(text, false, None, None));
                body.push_str("</w:p>");
            }
            Block::NumberedItem {
                number,
                indent,
                text,
            } => {
                let left = 540 + (*indent as u32).min(4) * 360;
                body.push_str(&format!(
                    r#"<w:p><w:pPr><w:spacing w:after="100"/><w:ind w:left="{left}" w:hanging="320"/></w:pPr>"#
                ));
                body.push_str(&format!(
                    r#"<w:r><w:rPr><w:b/><w:color w:val="4338CA"/></w:rPr><w:t xml:space="preserve">{} </w:t></w:r>"#,
                    xml_escape(number)
                ));
                body.push_str(&render_docx_runs(text, false, None, None));
                body.push_str("</w:p>");
            }
            Block::Blockquote(text) => {
                body.push_str(
                    r#"<w:p><w:pPr><w:spacing w:before="140" w:after="160"/><w:ind w:left="480" w:right="240"/><w:pBdr><w:left w:val="single" w:sz="18" w:space="10" w:color="6366F1"/></w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="EEF2FF"/></w:pPr>"#,
                );
                body.push_str(&render_docx_runs(text, false, Some("312E81"), None));
                body.push_str("</w:p>");
            }
            Block::CodeBlock { code } => {
                body.push_str(
                    r#"<w:p><w:pPr><w:spacing w:before="120" w:after="160" w:line="240" w:lineRule="auto"/><w:ind w:left="240" w:right="240"/><w:pBdr><w:left w:val="single" w:sz="12" w:space="8" w:color="CBD5E1"/></w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="F1F5F9"/></w:pPr>"#,
                );
                for (idx, line) in code.lines().enumerate() {
                    if idx > 0 {
                        body.push_str(r#"<w:r><w:br/></w:r>"#);
                    }
                    body.push_str(&format!(
                        r#"<w:r><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas"/><w:color w:val="0F172A"/><w:sz w:val="19"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r>"#,
                        xml_escape(line)
                    ));
                }
                body.push_str("</w:p>");
            }
            Block::Table { headers, rows } => {
                let col_count = headers
                    .len()
                    .max(rows.iter().map(|r| r.len()).max().unwrap_or(1))
                    .max(1);
                let col_w = 9360 / col_count;

                body.push_str(
                    r#"<w:tbl><w:tblPr><w:tblW w:w="9360" w:type="dxa"/><w:tblBorders><w:top w:val="single" w:sz="6" w:color="CBD5E1"/><w:bottom w:val="single" w:sz="6" w:color="CBD5E1"/><w:left w:val="single" w:sz="4" w:color="E2E8F0"/><w:right w:val="single" w:sz="4" w:color="E2E8F0"/><w:insideH w:val="single" w:sz="4" w:color="E2E8F0"/><w:insideV w:val="single" w:sz="4" w:color="E2E8F0"/></w:tblBorders><w:tblCellMar><w:top w:w="100" w:type="dxa"/><w:bottom w:w="100" w:type="dxa"/><w:left w:w="140" w:type="dxa"/><w:right w:w="140" w:type="dxa"/></w:tblCellMar></w:tblPr>"#,
                );

                // Header row
                body.push_str("<w:tr><w:trPr><w:tblHeader/></w:trPr>");
                for c in 0..col_count {
                    let cell = headers.get(c).map(|s| s.as_str()).unwrap_or("");
                    body.push_str(&format!(
                        r#"<w:tc><w:tcPr><w:tcW w:w="{col_w}" w:type="dxa"/><w:shd w:val="clear" w:color="auto" w:fill="1E1B4B"/></w:tcPr><w:p><w:pPr><w:spacing w:after="0"/></w:pPr>"#
                    ));
                    body.push_str(&render_docx_runs(cell, true, Some("FFFFFF"), Some(20)));
                    body.push_str("</w:p></w:tc>");
                }
                body.push_str("</w:tr>");

                // Data rows
                for (r_idx, row) in rows.iter().enumerate() {
                    let fill = if r_idx % 2 == 1 { "F8FAFC" } else { "FFFFFF" };
                    body.push_str("<w:tr>");
                    for c in 0..col_count {
                        let cell = row.get(c).map(|s| s.as_str()).unwrap_or("");
                        body.push_str(&format!(
                            r#"<w:tc><w:tcPr><w:tcW w:w="{col_w}" w:type="dxa"/><w:shd w:val="clear" w:color="auto" w:fill="{fill}"/></w:tcPr><w:p><w:pPr><w:spacing w:after="0"/></w:pPr>"#
                        ));
                        body.push_str(&render_docx_runs(cell, false, Some("1E293B"), Some(20)));
                        body.push_str("</w:p></w:tc>");
                    }
                    body.push_str("</w:tr>");
                }

                body.push_str("</w:tbl><w:p><w:pPr><w:spacing w:after=\"120\"/></w:pPr></w:p>");
            }
            Block::HorizontalRule => {
                body.push_str(
                    r#"<w:p><w:pPr><w:spacing w:before="120" w:after="160"/><w:pBdr><w:bottom w:val="single" w:sz="6" w:space="4" w:color="CBD5E1"/></w:pBdr></w:pPr></w:p>"#,
                );
            }
            Block::PageBreak => {
                body.push_str(r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#);
            }
        }
    }

    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    {body}
    <w:sectPr>
      <w:pgSz w:w="12240" w:h="15840"/>
      <w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/>
    </w:sectPr>
  </w:body>
</w:document>"#
    )
}

pub struct DocOptions<'a> {
    pub path: &'a str,
    pub title: Option<&'a str>,
    pub subtitle: Option<&'a str>,
    pub author: Option<&'a str>,
    pub markdown: Option<&'a str>,
    pub source_md: Option<&'a str>,
    pub chapter_page_breaks: bool,
    pub open_after: bool,
}

/// Build a styled native Microsoft Word `.docx` document from Markdown (inline or `source_md`).
pub fn create_docx(opts: DocOptions<'_>) -> Result<String, String> {
    let md = load_markdown_input(opts.markdown, opts.source_md)?;
    let resolved = resolve_path(opts.path, Some("docx"))?;
    ensure_parent_dir(&resolved)?;

    let blocks = parse_markdown(&md);
    let doc_xml = build_document_xml(
        opts.title,
        opts.subtitle,
        opts.author,
        &blocks,
        opts.chapter_page_breaks,
    );

    let file = File::create(&resolved)
        .map_err(|e| format!("Failed creating {}: {e}", resolved.display()))?;
    let mut zip = ZipWriter::new(file);
    let zip_opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let parts: &[(&str, &str)] = &[
        ("[Content_Types].xml", CONTENT_TYPES_XML),
        ("_rels/.rels", ROOT_RELS_XML),
        ("word/_rels/document.xml.rels", DOC_RELS_XML),
        ("word/styles.xml", STYLES_XML),
        ("word/document.xml", &doc_xml),
    ];

    for (name, xml) in parts {
        zip.start_file(*name, zip_opts)
            .map_err(|e| format!("DOCX zip start_file {name} failed: {e}"))?;
        zip.write_all(xml.as_bytes())
            .map_err(|e| format!("DOCX zip write {name} failed: {e}"))?;
    }
    zip.finish()
        .map_err(|e| format!("DOCX zip finish failed: {e}"))?;

    let size_kb = fs::metadata(&resolved)
        .map(|m| m.len() as f64 / 1024.0)
        .unwrap_or(0.0);
    let words = md.split_whitespace().count();
    let est_pages = ((words as f64) / 350.0).max(1.0);

    let mut summary = format!(
        "Created DOCX: {} ({:.1} KB, {} words, ~{:.1} pages)",
        resolved.display(),
        size_kb,
        words,
        est_pages
    );
    if opts.open_after {
        if let Err(e) = open_file(&resolved.to_string_lossy()) {
            summary.push_str(&format!(" [warning: open failed: {e}]"));
        } else {
            summary.push_str(" [opened in default app]");
        }
    }
    Ok(summary)
}

// ===========================================================================
// Native PDF Generator (Styled Print HTML -> Headless Edge / Chrome PDF)
// ===========================================================================

fn render_html_runs(text: &str) -> String {
    let mut out = String::new();
    for run in parse_inline(text) {
        let escaped = html_escape(&run.text);
        if run.code {
            out.push_str(&format!("<code>{escaped}</code>"));
        } else if run.bold && run.italic {
            out.push_str(&format!("<strong><em>{escaped}</em></strong>"));
        } else if run.bold {
            out.push_str(&format!("<strong>{escaped}</strong>"));
        } else if run.italic {
            out.push_str(&format!("<em>{escaped}</em>"));
        } else {
            out.push_str(&escaped);
        }
    }
    out
}

fn build_print_html(
    title: Option<&str>,
    subtitle: Option<&str>,
    author: Option<&str>,
    blocks: &[Block],
    chapter_page_breaks: bool,
) -> String {
    let doc_title = title.unwrap_or("Document");
    let mut body = String::with_capacity(blocks.len() * 256);

    if let Some(t) = title.map(str::trim).filter(|s| !s.is_empty()) {
        body.push_str(r#"<section class="cover"><div class="cover-bar"></div>"#);
        body.push_str(&format!("<h1>{}</h1>", html_escape(t)));
        if let Some(sub) = subtitle.map(str::trim).filter(|s| !s.is_empty()) {
            body.push_str(&format!(r#"<p class="subtitle">{}</p>"#, html_escape(sub)));
        }
        if let Some(auth) = author.map(str::trim).filter(|s| !s.is_empty()) {
            body.push_str(&format!(r#"<p class="author">{}</p>"#, html_escape(auth)));
        }
        body.push_str("</section>");
    }

    let h1_count = blocks
        .iter()
        .filter(|b| matches!(b, Block::Heading { level: 1, .. }))
        .count();
    let auto_break_h1 = chapter_page_breaks && h1_count >= 2;
    let mut seen_h1 = 0usize;

    let mut i = 0;
    while i < blocks.len() {
        match &blocks[i] {
            Block::Heading { level, text } => {
                let cls = if *level == 1 {
                    seen_h1 += 1;
                    if auto_break_h1 && seen_h1 > 1 {
                        r#" class="chapter-break""#
                    } else {
                        ""
                    }
                } else {
                    ""
                };
                body.push_str(&format!(
                    "<h{level}{cls}>{}</h{level}>",
                    render_html_runs(text)
                ));
                i += 1;
            }
            Block::Paragraph(text) => {
                body.push_str(&format!("<p>{}</p>", render_html_runs(text)));
                i += 1;
            }
            Block::BulletItem { .. } => {
                body.push_str("<ul>");
                while i < blocks.len() {
                    if let Block::BulletItem { text, .. } = &blocks[i] {
                        body.push_str(&format!("<li>{}</li>", render_html_runs(text)));
                        i += 1;
                    } else {
                        break;
                    }
                }
                body.push_str("</ul>");
            }
            Block::NumberedItem { .. } => {
                body.push_str("<ol>");
                while i < blocks.len() {
                    if let Block::NumberedItem { text, .. } = &blocks[i] {
                        body.push_str(&format!("<li>{}</li>", render_html_runs(text)));
                        i += 1;
                    } else {
                        break;
                    }
                }
                body.push_str("</ol>");
            }
            Block::Blockquote(text) => {
                body.push_str(&format!(
                    "<blockquote>{}</blockquote>",
                    render_html_runs(text)
                ));
                i += 1;
            }
            Block::CodeBlock { code } => {
                body.push_str(&format!("<pre><code>{}</code></pre>", html_escape(code)));
                i += 1;
            }
            Block::Table { headers, rows } => {
                body.push_str("<table><thead><tr>");
                for h in headers {
                    body.push_str(&format!("<th>{}</th>", render_html_runs(h)));
                }
                body.push_str("</tr></thead><tbody>");
                for r in rows {
                    body.push_str("<tr>");
                    for cell in r {
                        body.push_str(&format!("<td>{}</td>", render_html_runs(cell)));
                    }
                    body.push_str("</tr>");
                }
                body.push_str("</tbody></table>");
                i += 1;
            }
            Block::HorizontalRule => {
                body.push_str("<hr/>");
                i += 1;
            }
            Block::PageBreak => {
                body.push_str(r#"<div class="page-break"></div>"#);
                i += 1;
            }
        }
    }

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8">
<title>{title}</title>
<style>
  @page {{
    size: letter;
    margin: 0.85in 0.85in 0.9in 0.85in;
  }}
  * {{ box-sizing: border-box; }}
  body {{
    font-family: "Segoe UI", -apple-system, BlinkMacSystemFont, "Helvetica Neue", Arial, sans-serif;
    color: #1e293b;
    font-size: 10.5pt;
    line-height: 1.62;
    margin: 0;
  }}
  .cover {{
    min-height: 9.2in;
    display: flex;
    flex-direction: column;
    justify-content: center;
    page-break-after: always;
    break-after: page;
    padding: 0 0.25in;
  }}
  .cover-bar {{
    width: 96px;
    height: 8px;
    background: linear-gradient(90deg, #4f46e5, #06b6d4);
    border-radius: 4px;
    margin-bottom: 28px;
  }}
  .cover h1 {{
    font-size: 32pt;
    line-height: 1.15;
    color: #1e1b4b;
    border: none;
    margin: 0 0 18px 0;
    padding: 0;
  }}
  .cover .subtitle {{
    font-size: 15pt;
    color: #475569;
    margin: 0 0 48px 0;
  }}
  .cover .author {{
    font-size: 12pt;
    font-weight: 600;
    color: #334155;
    margin-top: 24px;
  }}
  .chapter-break, .page-break {{
    page-break-before: always;
    break-before: page;
  }}
  h1 {{
    font-size: 20pt;
    color: #1e1b4b;
    border-bottom: 2px solid #6366f1;
    padding-bottom: 6px;
    margin: 22px 0 12px 0;
    break-after: avoid;
  }}
  h2 {{
    font-size: 14.5pt;
    color: #312e81;
    margin: 20px 0 8px 0;
    break-after: avoid;
  }}
  h3 {{
    font-size: 12pt;
    color: #4338ca;
    margin: 16px 0 6px 0;
    break-after: avoid;
  }}
  h4 {{
    font-size: 10.5pt;
    color: #475569;
    font-style: italic;
    margin: 12px 0 4px 0;
    break-after: avoid;
  }}
  p {{ margin: 0 0 10px 0; text-align: justify; }}
  ul, ol {{ margin: 0 0 12px 0; padding-left: 22px; }}
  li {{ margin-bottom: 5px; }}
  blockquote {{
    margin: 14px 0;
    padding: 10px 14px;
    border-left: 4px solid #6366f1;
    background: #eef2ff;
    color: #312e81;
    border-radius: 0 6px 6px 0;
  }}
  code {{
    font-family: Consolas, "Cascadia Mono", monospace;
    background: #f1f5f9;
    padding: 1px 5px;
    border-radius: 4px;
    font-size: 9.5pt;
  }}
  pre {{
    background: #f1f5f9;
    border-left: 3px solid #94a3b8;
    padding: 10px 12px;
    border-radius: 4px;
    overflow-x: auto;
    font-size: 9pt;
    line-height: 1.45;
  }}
  pre code {{ background: none; padding: 0; }}
  table {{
    width: 100%;
    border-collapse: collapse;
    margin: 14px 0;
    font-size: 9.5pt;
  }}
  thead {{ display: table-header-group; }}
  th {{
    background: #1e1b4b;
    color: #ffffff;
    text-align: left;
    padding: 8px 10px;
    font-weight: 600;
  }}
  td {{
    padding: 7px 10px;
    border-bottom: 1px solid #e2e8f0;
  }}
  tbody tr:nth-child(even) {{ background: #f8fafc; }}
  hr {{
    border: none;
    border-top: 1px solid #cbd5e1;
    margin: 16px 0;
  }}
</style>
</head>
<body>
{body}
</body>
</html>"#,
        title = html_escape(doc_title),
        body = body
    )
}

fn find_headless_chromium() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        candidates.push(PathBuf::from(
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        ));
        candidates.push(PathBuf::from(
            r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        ));
        candidates.push(PathBuf::from(
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        ));
        candidates.push(PathBuf::from(
            r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
        ));
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            candidates.push(PathBuf::from(&local).join(r"Microsoft\Edge\Application\msedge.exe"));
            candidates.push(PathBuf::from(&local).join(r"Google\Chrome\Application\chrome.exe"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        candidates.push(PathBuf::from(
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        ));
        candidates.push(PathBuf::from(
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        ));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for bin in ["google-chrome", "chromium", "chromium-browser", "microsoft-edge"] {
            candidates.push(PathBuf::from(format!("/usr/bin/{bin}")));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// Build a publication-styled `.pdf` from Markdown (inline or `source_md`) using headless Edge/Chrome.
pub fn create_pdf(opts: DocOptions<'_>) -> Result<String, String> {
    let md = load_markdown_input(opts.markdown, opts.source_md)?;
    let resolved = resolve_path(opts.path, Some("pdf"))?;
    ensure_parent_dir(&resolved)?;

    let browser = find_headless_chromium().ok_or_else(|| {
        "No headless Chromium browser (Edge/Chrome) found for PDF rendering".to_string()
    })?;

    let blocks = parse_markdown(&md);
    let html = build_print_html(
        opts.title,
        opts.subtitle,
        opts.author,
        &blocks,
        opts.chapter_page_breaks,
    );

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_html = std::env::temp_dir().join(format!("phantom_pdf_{stamp}.html"));
    fs::write(&tmp_html, html)
        .map_err(|e| format!("Failed writing temp HTML {}: {e}", tmp_html.display()))?;

    let html_url = format!(
        "file:///{}",
        tmp_html.to_string_lossy().replace('\\', "/")
    );
    let pdf_arg = format!("--print-to-pdf={}", resolved.display());

    let run_browser = |headless_flag: &str| -> Result<std::process::Output, String> {
        let mut cmd = Command::new(&browser);
        cmd.arg(headless_flag)
            .arg("--disable-gpu")
            .arg("--no-pdf-header-footer")
            .arg("--allow-file-access-from-files")
            .arg(&pdf_arg)
            .arg(&html_url);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.output()
            .map_err(|e| format!("Failed launching {}: {e}", browser.display()))
    };

    let output = run_browser("--headless=new")?;
    let valid_pdf = |p: &Path| -> bool {
        fs::read(p)
            .map(|b| b.len() > 100 && b.starts_with(b"%PDF-"))
            .unwrap_or(false)
    };

    if !valid_pdf(&resolved) {
        let _ = run_browser("--headless");
    }

    let _ = fs::remove_file(&tmp_html);

    if !valid_pdf(&resolved) {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "PDF generation did not produce a valid PDF at {} (status: {}, stderr: {})",
            resolved.display(),
            output.status,
            stderr.trim()
        ));
    }

    let size_kb = fs::metadata(&resolved)
        .map(|m| m.len() as f64 / 1024.0)
        .unwrap_or(0.0);
    let words = md.split_whitespace().count();
    let est_pages = ((words as f64) / 350.0).max(1.0);

    let mut summary = format!(
        "Created PDF: {} ({:.1} KB, {} words, ~{:.1} pages)",
        resolved.display(),
        size_kb,
        words,
        est_pages
    );
    if opts.open_after {
        if let Err(e) = open_file(&resolved.to_string_lossy()) {
            summary.push_str(&format!(" [warning: open failed: {e}]"));
        } else {
            summary.push_str(" [opened in default app]");
        }
    }
    Ok(summary)
}

// ===========================================================================
// OS Window & App Management (`list_windows`, `focus_window`, `launch_app`)
// ===========================================================================

#[cfg(windows)]
#[derive(Debug, Clone)]
struct TopWindowInfo {
    hwnd: isize,
    title: String,
    exe: String,
    minimized: bool,
    active: bool,
}

#[cfg(windows)]
fn enumerate_top_windows() -> Vec<TopWindowInfo> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    };

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return BOOL(1);
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let got = GetWindowTextW(hwnd, &mut buf);
        if got <= 0 {
            return BOOL(1);
        }
        let title = String::from_utf16_lossy(&buf[..got as usize]).trim().to_string();
        if title.is_empty()
            || title == "Program Manager"
            || title == "Windows Input Experience"
            || title == "Phantom HUD"
        {
            return BOOL(1);
        }

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let mut exe = String::new();
        if pid != 0 {
            if let Ok(proc_h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                let mut pbuf = vec![0u16; 512];
                let mut plen = pbuf.len() as u32;
                if QueryFullProcessImageNameW(
                    proc_h,
                    PROCESS_NAME_WIN32,
                    PWSTR(pbuf.as_mut_ptr()),
                    &mut plen,
                )
                .is_ok()
                {
                    let full = String::from_utf16_lossy(&pbuf[..plen as usize]);
                    exe = Path::new(&full)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or(full);
                }
                let _ = CloseHandle(proc_h);
            }
        }

        let list = &mut *(lparam.0 as *mut Vec<TopWindowInfo>);
        list.push(TopWindowInfo {
            hwnd: hwnd.0 as isize,
            title,
            exe,
            minimized: IsIconic(hwnd).as_bool(),
            active: hwnd == GetForegroundWindow(),
        });
        BOOL(1)
    }

    let mut out: Vec<TopWindowInfo> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

/// List all visible desktop windows (title, process name, active/minimized state).
pub fn list_windows() -> Result<String, String> {
    #[cfg(windows)]
    {
        let wins = enumerate_top_windows();
        if wins.is_empty() {
            return Ok("[Open Windows: none]".into());
        }
        let mut lines = vec![format!("[Open Windows ({})]", wins.len())];
        for (idx, w) in wins.iter().take(40).enumerate() {
            let state = if w.active {
                " [ACTIVE]"
            } else if w.minimized {
                " [MINIMIZED]"
            } else {
                ""
            };
            let exe = if w.exe.is_empty() {
                String::new()
            } else {
                format!(" ({})", w.exe)
            };
            lines.push(format!("{}. {:?}{}{}", idx + 1, w.title, exe, state));
        }
        Ok(lines.join("\n"))
    }
    #[cfg(not(windows))]
    {
        Ok("[list_windows is currently implemented for Windows]".into())
    }
}

/// Instantly restore and focus a running window matching `query` (by title or exe name).
pub fn focus_window(query: &str) -> Result<String, String> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Err("focus_window requires a non-empty `query` (e.g. \"FL Studio\", \"Chrome\")".into());
    }

    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
        use windows::Win32::UI::WindowsAndMessaging::{
            BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, IsIconic,
            SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
        };

        let wins = enumerate_top_windows();
        let is_browser_exe = |exe: &str| {
            let e = exe.to_ascii_lowercase();
            matches!(
                e.as_str(),
                "chrome.exe" | "msedge.exe" | "firefox.exe" | "brave.exe" | "opera.exe" | "vivaldi.exe"
            )
        };
        // Prioritize native desktop app matches over browser tabs whose page title happens to contain `query`
        // (e.g. focus `Notion.exe` instead of `Notion - Google Chrome`!).
        let matched = wins
            .iter()
            .find(|w| !is_browser_exe(&w.exe) && w.exe.to_ascii_lowercase().contains(&q))
            .or_else(|| {
                wins.iter()
                    .find(|w| !is_browser_exe(&w.exe) && w.title.to_ascii_lowercase().contains(&q))
            })
            .or_else(|| wins.iter().find(|w| w.exe.to_ascii_lowercase().contains(&q)))
            .or_else(|| wins.iter().find(|w| w.title.to_ascii_lowercase().contains(&q)))
            .cloned()
            .ok_or_else(|| {
                let sample: Vec<String> = wins
                    .iter()
                    .take(12)
                    .map(|w| format!("{:?} ({})", w.title, w.exe))
                    .collect();
                format!(
                    "No open window matched {query:?}. Open windows: {}",
                    sample.join(", ")
                )
            })?;

        let hwnd = HWND(matched.hwnd as *mut core::ffi::c_void);
        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            } else {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }
            let fg = GetForegroundWindow();
            let fg_tid = GetWindowThreadProcessId(fg, None);
            let cur_tid = GetCurrentThreadId();
            let attached = fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            if attached {
                let _ = AttachThreadInput(cur_tid, fg_tid, false);
            }
        }
        std::thread::sleep(Duration::from_millis(140));
        Ok(format!(
            "Focused window {:?} ({})",
            matched.title, matched.exe
        ))
    }

    #[cfg(not(windows))]
    {
        Err(format!("focus_window({query:?}) not yet implemented on this OS"))
    }
}

/// Launch any application, executable, URL, or registered protocol cleanly via the OS shell.
pub fn launch_app(target: &str, args: Option<&str>) -> Result<String, String> {
    let t = target.trim();
    if t.is_empty() {
        return Err("launch_app requires a non-empty top-level \"target\" field (e.g. {\"action\":\"launch_app\",\"target\":\"ms-settings:display\"})".into());
    }

    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let verb: Vec<u16> = "open\0".encode_utf16().collect();
        let file_w: Vec<u16> = format!("{t}\0").encode_utf16().collect();
        let args_w: Option<Vec<u16>> = args
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|a| format!("{a}\0").encode_utf16().collect());
        let args_ptr = match &args_w {
            Some(v) => PCWSTR(v.as_ptr()),
            None => PCWSTR::null(),
        };

        let hinst = unsafe {
            ShellExecuteW(
                None,
                PCWSTR(verb.as_ptr()),
                PCWSTR(file_w.as_ptr()),
                args_ptr,
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if (hinst.0 as isize) <= 32 {
            return Err(format!(
                "ShellExecuteW failed (code {}) launching {t:?}",
                hinst.0 as isize
            ));
        }
        Ok(format!("Launched {t:?}"))
    }

    #[cfg(not(windows))]
    {
        let mut cmd = Command::new(t);
        if let Some(a) = args.map(str::trim).filter(|s| !s.is_empty()) {
            cmd.args(a.split_whitespace());
        }
        cmd.spawn()
            .map_err(|e| format!("Failed launching {t:?}: {e}"))?;
        Ok(format!("Launched {t:?}"))
    }
}

// ===========================================================================
// Safe Shell Runner (`run_command`)
// ===========================================================================

const BLOCKED_CMD_PATTERNS: &[&str] = &[
    "format c:",
    "format d:",
    "diskpart",
    "bcdedit",
    "rm -rf /",
    "del /s /q c:\\",
    "del /f /s /q c:\\",
    "rd /s /q c:\\",
    "remove-item -recurse c:\\",
    "remove-item -force -recurse c:\\",
    "reg delete hklm",
    "shutdown /",
    "shutdown -",
    "stop-computer",
    "restart-computer",
];

/// Execute a PowerShell (Windows) or shell (Unix) command with timeout, Esc-abort, and safety checks.
pub fn run_command(command: &str, cwd: Option<&str>, timeout_secs: u64) -> Result<String, String> {
    let cmd_str = command.trim();
    if cmd_str.is_empty() {
        return Err("run_command requires a non-empty top-level \"command\" field (e.g. {\"action\":\"run_command\",\"command\":\"...\"})".into());
    }
    let lower = cmd_str.to_ascii_lowercase();
    for bad in BLOCKED_CMD_PATTERNS {
        if lower.contains(bad) {
            return Err(format!(
                "Blocked potentially destructive command matching safety rule ({bad:?})"
            ));
        }
    }

    let timeout = Duration::from_secs(timeout_secs.clamp(2, 120));
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("powershell.exe");
        c.args(["-NoProfile", "-NonInteractive", "-Command", cmd_str]);
        #[cfg(windows)]
        c.creation_flags(CREATE_NO_WINDOW);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", cmd_str]);
        c
    };

    if let Some(dir) = cwd.map(str::trim).filter(|s| !s.is_empty()) {
        let p = resolve_path(dir, None)?;
        if p.is_dir() {
            cmd.current_dir(p);
        }
    }

    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed spawning shell command: {e}"))?;

    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    let stdout_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut s) = stdout_pipe.take() {
            let _ = s.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).to_string()
    });
    let stderr_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut s) = stderr_pipe.take() {
            let _ = s.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).to_string()
    });

    let start = Instant::now();
    let status = loop {
        if crate::hands::is_aborted() {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Command aborted by Esc kill switch".into());
        }
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "Command timed out after {}s: {cmd_str:?}",
                        timeout.as_secs()
                    ));
                }
                std::thread::sleep(Duration::from_millis(35));
            }
            Err(e) => return Err(format!("Command wait error: {e}")),
        }
    };

    let out = stdout_handle.join().unwrap_or_default();
    let err = stderr_handle.join().unwrap_or_default();
    let code = status.code().unwrap_or(-1);

    let mut combined = format!(
        "[Command exit={code} in {}ms]\n",
        start.elapsed().as_millis()
    );
    if !out.trim().is_empty() {
        combined.push_str(out.trim());
    }
    if !err.trim().is_empty() {
        if !out.trim().is_empty() {
            combined.push_str("\n[stderr]\n");
        }
        combined.push_str(err.trim());
    }
    if out.trim().is_empty() && err.trim().is_empty() {
        combined.push_str("(no output)");
    }

    let max_chars = 6000;
    if combined.chars().count() > max_chars {
        let clipped: String = combined.chars().take(max_chars).collect();
        Ok(format!("{clipped}\n... [truncated to {max_chars} chars]"))
    } else {
        Ok(combined)
    }
}

// ===========================================================================
// Filesystem & Archive Tools (`list_dir`, `unzip_file`)
// ===========================================================================

/// List files and subdirectories inside `path` (default: `Desktop\PhantomOutput`).
pub fn list_dir(path: Option<&str>, max_entries: usize) -> Result<String, String> {
    let dir = match path.map(str::trim).filter(|s| !s.is_empty()) {
        Some(p) => resolve_path(p, None)?,
        None => default_output_dir(),
    };
    if !dir.is_dir() {
        return Err(format!("Directory does not exist: {}", dir.display()));
    }
    let mut dirs: Vec<String> = Vec::new();
    let mut files: Vec<String> = Vec::new();
    let rd = fs::read_dir(&dir)
        .map_err(|e| format!("Failed reading directory {}: {e}", dir.display()))?;
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if let Ok(meta) = entry.metadata() {
            if meta.is_dir() {
                dirs.push(format!("[DIR]  {name}/"));
            } else {
                let sz = meta.len();
                let sz_str = if sz >= 1024 * 1024 {
                    format!("{:.2} MB", sz as f64 / (1024.0 * 1024.0))
                } else if sz >= 1024 {
                    format!("{:.1} KB", sz as f64 / 1024.0)
                } else {
                    format!("{sz} B")
                };
                files.push(format!("[FILE] {name} ({sz_str})"));
            }
        }
    }
    dirs.sort();
    files.sort();
    let total = dirs.len() + files.len();
    let limit = max_entries.clamp(10, 200);
    let mut lines = vec![format!("[Directory: {} ({total} items)]", dir.display())];
    for item in dirs.into_iter().chain(files.into_iter()).take(limit) {
        lines.push(item);
    }
    if total > limit {
        lines.push(format!("... ({} more items omitted)", total - limit));
    }
    Ok(lines.join("\n"))
}

/// Extract a `.zip` archive cleanly (with Zip Slip path safety).
pub fn unzip_file(zip_path: &str, dest_dir: Option<&str>) -> Result<String, String> {
    let src = resolve_path(zip_path, None)?;
    if !src.is_file() {
        return Err(format!("ZIP archive not found: {}", src.display()));
    }
    let dest = match dest_dir.map(str::trim).filter(|s| !s.is_empty()) {
        Some(d) => resolve_path(d, None)?,
        None => {
            let stem = src
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "extracted".into());
            src.parent()
                .map(|p| p.join(&stem))
                .unwrap_or_else(|| default_output_dir().join(&stem))
        }
    };
    fs::create_dir_all(&dest)
        .map_err(|e| format!("Failed creating extract dir {}: {e}", dest.display()))?;

    let f = File::open(&src).map_err(|e| format!("Failed opening {}: {e}", src.display()))?;
    let mut archive =
        ZipArchive::new(f).map_err(|e| format!("Invalid ZIP archive {}: {e}", src.display()))?;
    let mut count = 0usize;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("ZIP entry error at #{i}: {e}"))?;
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue; // skip unsafe path traversal entries
        };
        let out_path = dest.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path)
                .map_err(|e| format!("Failed creating {}: {e}", out_path.display()))?;
        } else {
            ensure_parent_dir(&out_path)?;
            let mut out_f = File::create(&out_path)
                .map_err(|e| format!("Failed creating {}: {e}", out_path.display()))?;
            std::io::copy(&mut entry, &mut out_f)
                .map_err(|e| format!("Failed extracting {}: {e}", out_path.display()))?;
            count += 1;
        }
    }

    Ok(format!("Extracted {count} files -> {}", dest.display()))
}

// ===========================================================================
// Headless Web Fetch & Verified Download (`fetch_url`, `download_file`)
// ===========================================================================

fn strip_html_to_text(html: &str) -> String {
    // Remove script, style, noscript, svg blocks case-insensitively
    let mut s = html.to_string();
    for tag in ["script", "style", "noscript", "svg"] {
        let open = format!("<{tag}");
        let close = format!("</{tag}>");
        loop {
            let lower = s.to_ascii_lowercase();
            let Some(start) = lower.find(&open) else {
                break;
            };
            if let Some(end_rel) = lower[start..].find(&close) {
                let end = start + end_rel + close.len();
                s.replace_range(start..end, " ");
            } else {
                s.truncate(start);
                break;
            }
        }
    }

    // Replace block-level boundaries with newlines and strip remaining HTML tags
    let mut out = String::with_capacity(s.len() / 2);
    let mut in_tag = false;
    let mut tag_buf = String::new();
    for ch in s.chars() {
        match ch {
            '<' => {
                in_tag = true;
                tag_buf.clear();
            }
            '>' if in_tag => {
                in_tag = false;
                let t = tag_buf
                    .trim_start_matches('/')
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if matches!(
                    t.as_str(),
                    "p" | "br" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
                        | "section" | "article" | "blockquote" | "hr"
                ) {
                    out.push('\n');
                } else {
                    out.push(' ');
                }
            }
            _ if in_tag => tag_buf.push(ch),
            _ => out.push(ch),
        }
    }

    // Decode common HTML entities
    let decoded = out
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&mdash;", " - ")
        .replace("&ndash;", "–");

    // Clean whitespace line-by-line
    let mut lines: Vec<String> = Vec::new();
    for line in decoded.lines() {
        let compact = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !compact.is_empty() {
            lines.push(compact);
        }
    }
    lines.join("\n")
}

/// Fetch any webpage headlessly and return clean readable text (up to `max_chars`).
pub async fn fetch_url(url: &str, max_chars: usize) -> Result<String, String> {
    let u = url.trim();
    if !(u.starts_with("http://") || u.starts_with("https://")) {
        return Err("fetch_url requires an http:// or https:// URL".into());
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let resp = client
        .get(u)
        .send()
        .await
        .map_err(|e| format!("Failed fetching {u}: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("HTTP {status} fetching {u}"));
    }
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let raw = resp
        .text()
        .await
        .map_err(|e| format!("Failed reading body from {u}: {e}"))?;

    let clean = if content_type.contains("text/plain") || content_type.contains("application/json")
    {
        raw
    } else {
        strip_html_to_text(&raw)
    };

    let limit = max_chars.clamp(400, 16_000);
    let total_chars = clean.chars().count();
    let clipped = if total_chars > limit {
        let s: String = clean.chars().take(limit).collect();
        format!("{s}\n... [truncated: showing {limit} of {total_chars} chars]")
    } else {
        clean
    };
    Ok(format!("[Fetched: {u} | {total_chars} chars]\n{clipped}"))
}

/// Download a file directly via HTTP(S) into Downloads (or specified path) and verify size.
pub async fn download_file(url: &str, path: Option<&str>) -> Result<String, String> {
    let u = url.trim();
    if !(u.starts_with("http://") || u.starts_with("https://")) {
        return Err("download_file requires an http:// or https:// URL".into());
    }
    let resolved = match path.map(str::trim).filter(|s| !s.is_empty()) {
        Some(p) => resolve_path(p, None)?,
        None => {
            let fname = u
                .split('?')
                .next()
                .unwrap_or(u)
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty() && s.len() < 120)
                .unwrap_or("downloaded_file.bin");
            let base = std::env::var("USERPROFILE")
                .or_else(|_| std::env::var("HOME"))
                .map(|h| PathBuf::from(h).join("Downloads"))
                .unwrap_or_else(|_| default_output_dir());
            base.join(fname)
        }
    };
    ensure_parent_dir(&resolved)?;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;
    let resp = client
        .get(u)
        .send()
        .await
        .map_err(|e| format!("Download request failed: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("HTTP {status} downloading {u}"));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Download read error: {e}"))?;
    fs::write(&resolved, &bytes)
        .map_err(|e| format!("Failed saving {}: {e}", resolved.display()))?;

    let sz = bytes.len();
    let sz_str = if sz >= 1024 * 1024 {
        format!("{:.2} MB", sz as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.1} KB", sz as f64 / 1024.0)
    };
    Ok(format!("Downloaded {sz_str} -> {}", resolved.display()))
}

// ===========================================================================
// Pure-Rust Studio MIDI Generator (`create_midi` - SMF Format 1, 480 TPQN)
// ===========================================================================

fn parse_midi_pitch(val: &Value) -> Option<u8> {
    if let Some(n) = val.as_u64() {
        return Some(n.min(127) as u8);
    }
    let s = val.as_str()?.trim();
    if let Ok(n) = s.parse::<u8>() {
        return Some(n.min(127));
    }
    let bytes = s.as_bytes();
    if bytes.len() < 2 {
        return None;
    }
    let base: i32 = match (bytes[0] as char).to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let (acc, oct_idx) = match bytes[1] as char {
        '#' => (1, 2),
        'b' | 'B' => (-1, 2),
        _ => (0, 1),
    };
    let octave: i32 = s.get(oct_idx..)?.parse().ok()?;
    // Standard MIDI: C4 = 60, C-1 = 0
    let midi = (octave + 1) * 12 + base + acc;
    if (0..=127).contains(&midi) {
        Some(midi as u8)
    } else {
        None
    }
}

fn push_vlq(out: &mut Vec<u8>, mut value: u32) {
    let mut buf = [0u8; 5];
    let mut len = 0;
    buf[len] = (value & 0x7F) as u8;
    len += 1;
    value >>= 7;
    while value > 0 {
        buf[len] = ((value & 0x7F) as u8) | 0x80;
        len += 1;
        value >>= 7;
    }
    for i in (0..len).rev() {
        out.push(buf[i]);
    }
}

fn make_midi_chunk(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + data.len());
    out.extend_from_slice(tag);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(data);
    out
}

/// Build a multi-track Standard MIDI File (`.mid`, SMF Format 1, 480 TPQN) ready for FL Studio / any DAW.
///
/// JSON `tracks` format:
/// ```json
/// [
///   {
///     "name": "808 Bass",
///     "channel": 0,
///     "program": 38,
///     "loop_beats": 8.0,
///     "total_beats": 70.0,
///     "notes": [
///       {"pitch": "C2", "start": 0.0, "duration": 1.5, "velocity": 120},
///       {"pitch": "G#1", "start": 2.5, "duration": 1.0, "velocity": 115}
///     ]
///   }
/// ]
/// ```
pub fn create_midi(
    path: &str,
    bpm: f64,
    tracks_val: &Value,
    open_after: bool,
) -> Result<String, String> {
    let bpm = bpm.clamp(40.0, 260.0);
    let tracks_arr = tracks_val
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or_else(|| "create_midi requires a non-empty `tracks` array".to_string())?;

    let resolved = resolve_path(path, Some("mid"))?;
    ensure_parent_dir(&resolved)?;

    const TPQN: u16 = 480;
    let mut chunks: Vec<Vec<u8>> = Vec::new();

    // Track 0: Tempo + 4/4 Time Signature meta track
    let mut t0 = Vec::new();
    let us_per_beat = (60_000_000.0 / bpm).round() as u32;
    // Delta 0: Set Tempo (FF 51 03 tt tt tt)
    t0.extend_from_slice(&[
        0x00,
        0xFF,
        0x51,
        0x03,
        ((us_per_beat >> 16) & 0xFF) as u8,
        ((us_per_beat >> 8) & 0xFF) as u8,
        (us_per_beat & 0xFF) as u8,
    ]);
    // Delta 0: Time Signature 4/4
    t0.extend_from_slice(&[0x00, 0xFF, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08]);
    // End of track
    t0.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
    chunks.push(make_midi_chunk(b"MTrk", &t0));

    let mut total_notes = 0usize;
    let mut max_tick = 0u32;

    for (t_idx, trk) in tracks_arr.iter().enumerate() {
        let name = trk["name"]
            .as_str()
            .unwrap_or(if t_idx == 0 { "Track 1" } else { "Track" });
        let channel = trk["channel"].as_u64().unwrap_or(t_idx as u64).min(15) as u8;
        let program = trk.get("program").and_then(|v| v.as_u64()).map(|p| p.min(127) as u8);
        let loop_beats = trk["loop_beats"].as_f64().unwrap_or(0.0);
        let total_beats = trk["total_beats"].as_f64().unwrap_or(0.0);

        let mut events: Vec<(u32, u8, Vec<u8>)> = Vec::new(); // (tick, sort_order, bytes)

        if let Some(notes) = trk["notes"].as_array() {
            let repetitions: Vec<f64> = if loop_beats > 0.0 && total_beats > loop_beats {
                let mut offsets = Vec::new();
                let mut off = 0.0;
                while off < total_beats - 1e-6 {
                    offsets.push(off);
                    off += loop_beats;
                }
                offsets
            } else {
                vec![0.0]
            };

            for offset_beats in repetitions {
                for n in notes {
                    let Some(pitch) = parse_midi_pitch(&n["pitch"]) else {
                        continue;
                    };
                    let start_b = n["start"].as_f64().unwrap_or(0.0) + offset_beats;
                    if total_beats > 0.0 && start_b >= total_beats - 1e-6 {
                        continue;
                    }
                    let mut dur_b = n["duration"].as_f64().unwrap_or(0.5).max(0.0625);
                    if total_beats > 0.0 && start_b + dur_b > total_beats {
                        dur_b = (total_beats - start_b).max(0.0625);
                    }
                    let vel = n["velocity"].as_u64().unwrap_or(105).clamp(1, 127) as u8;

                    let on_tick = (start_b * TPQN as f64).round().max(0.0) as u32;
                    let off_tick = ((start_b + dur_b) * TPQN as f64).round().max((on_tick + 1) as f64) as u32;
                    max_tick = max_tick.max(off_tick);

                    // Sort note-off (order 0) before note-on (order 1) at the same tick
                    events.push((on_tick, 1, vec![0x90 | channel, pitch, vel]));
                    events.push((off_tick, 0, vec![0x80 | channel, pitch, 0]));
                    total_notes += 1;
                }
            }
        }

        events.sort_by_key(|e| (e.0, e.1));

        let mut data = Vec::with_capacity(events.len() * 6 + 64);
        // Track Name meta event
        let name_bytes = name.as_bytes();
        data.push(0x00);
        data.push(0xFF);
        data.push(0x03);
        push_vlq(&mut data, name_bytes.len() as u32);
        data.extend_from_slice(name_bytes);

        // Optional GM Program Change
        if let Some(prog) = program {
            if channel != 9 {
                data.extend_from_slice(&[0x00, 0xC0 | channel, prog]);
            }
        }

        let mut last_tick = 0u32;
        for (tick, _, bytes) in events {
            let delta = tick.saturating_sub(last_tick);
            push_vlq(&mut data, delta);
            data.extend_from_slice(&bytes);
            last_tick = tick;
        }
        // End of track
        data.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
        chunks.push(make_midi_chunk(b"MTrk", &data));
    }

    // MThd header (Format 1, num_tracks, 480 TPQN)
    let num_tracks = chunks.len() as u16;
    let mut header = Vec::with_capacity(6);
    header.extend_from_slice(&1u16.to_be_bytes());
    header.extend_from_slice(&num_tracks.to_be_bytes());
    header.extend_from_slice(&TPQN.to_be_bytes());

    let mut file_bytes = make_midi_chunk(b"MThd", &header);
    for c in chunks {
        file_bytes.extend_from_slice(&c);
    }
    fs::write(&resolved, &file_bytes)
        .map_err(|e| format!("Failed writing MIDI {}: {e}", resolved.display()))?;

    let duration_secs = (max_tick as f64 / TPQN as f64) * (60.0 / bpm);
    let mut summary = format!(
        "Created MIDI: {} ({} tracks, {} notes, {:.0} BPM, {:.1}s, {} bytes)",
        resolved.display(),
        tracks_arr.len(),
        total_notes,
        bpm,
        duration_secs,
        file_bytes.len()
    );
    if open_after {
        if let Err(e) = open_file(&resolved.to_string_lossy()) {
            summary.push_str(&format!(" [warning: open failed: {e}]"));
        } else {
            summary.push_str(" [opened in default app]");
        }
    }
    Ok(summary)
}

/// Capture a clean PNG screenshot of the active monitor (or an optional normalized `0..1000`
/// `[nx1, ny1, nx2, ny2]` crop region) and save it directly to disk on any display resolution.
pub fn take_screenshot(
    path: Option<&str>,
    region: Option<[f64; 4]>,
    monitor: Option<&crate::capture::MonitorInfo>,
) -> Result<String, String> {
    let mon = match monitor {
        Some(m) => m.clone(),
        None => crate::capture::select_monitor_for_rect([0, 0, 100, 100]),
    };
    let img = crate::capture::capture_monitor(&mon)?;
    let final_img = if let Some([nx1, ny1, nx2, ny2]) = region {
        let w = img.width() as f64;
        let h = img.height() as f64;
        let x1 = ((nx1.clamp(0.0, 1000.0) / 1000.0) * w).round() as u32;
        let y1 = ((ny1.clamp(0.0, 1000.0) / 1000.0) * h).round() as u32;
        let x2 = ((nx2.clamp(0.0, 1000.0) / 1000.0) * w).round() as u32;
        let y2 = ((ny2.clamp(0.0, 1000.0) / 1000.0) * h).round() as u32;
        let (lx, rx) = (x1.min(x2), x1.max(x2).min(img.width()));
        let (ty, by) = (y1.min(y2), y1.max(y2).min(img.height()));
        if rx > lx + 4 && by > ty + 4 {
            image::imageops::crop_imm(&img, lx, ty, rx - lx, by - ty).to_image()
        } else {
            img
        }
    } else {
        img
    };

    let resolved = match path.map(str::trim).filter(|s| !s.is_empty()) {
        Some(p) => resolve_path(p, Some("png"))?,
        None => {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            resolve_path(&format!("Pictures/Screenshots/phantom_{stamp}.png"), Some("png"))?
        }
    };
    ensure_parent_dir(&resolved)?;
    final_img
        .save(&resolved)
        .map_err(|e| format!("Failed saving screenshot {}: {e}", resolved.display()))?;

    let sz_kb = fs::metadata(&resolved)
        .map(|m| m.len() as f64 / 1024.0)
        .unwrap_or(0.0);
    Ok(format!(
        "Saved screenshot: {} ({}x{}, {:.1} KB)",
        resolved.display(),
        final_img.width(),
        final_img.height(),
        sz_kb
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_native_file_docx_and_pdf_tools() {
        let tmp = std::env::temp_dir().join("phantom_tools_test");
        let _ = fs::create_dir_all(&tmp);

        let md_path = tmp.join("book_draft.md");
        let docx_path = tmp.join("book_final.docx");
        let pdf_path = tmp.join("book_final.pdf");
        let midi_path = tmp.join("hard_808_test.mid");
        let _ = fs::remove_file(&md_path);
        let _ = fs::remove_file(&docx_path);
        let _ = fs::remove_file(&pdf_path);
        let _ = fs::remove_file(&midi_path);

        // 1. write_file (create + append)
        let r1 = write_file(
            &md_path.to_string_lossy(),
            "# Chapter 1: Overview\n\nThis is **bold** and *italic* with `inline code`.\n\n- Bullet one\n- Bullet two\n\n> A highlighted insight quote.",
            false,
        )
        .expect("write_file create failed");
        assert!(r1.contains("Wrote"));

        let r2 = write_file(
            &md_path.to_string_lossy(),
            "# Chapter 2: Data Table\n\n| Metric | Value |\n| --- | --- |\n| Jobs Analyzed | 10,000+ |\n| Risk Score | High |\n\n1. First step\n2. Second step",
            true,
        )
        .expect("write_file append failed");
        assert!(r2.contains("Appended"));

        // 2. read_file & list_dir
        let read_back = read_file(&md_path.to_string_lossy(), 4000).expect("read_file failed");
        assert!(read_back.contains("Chapter 1: Overview"));
        assert!(read_back.contains("Chapter 2: Data Table"));
        let dir_listing = list_dir(Some(&tmp.to_string_lossy()), 50).expect("list_dir failed");
        assert!(dir_listing.contains("book_draft.md"));

        // 3. create_docx from source_md & unzip_file check
        let docx_res = create_docx(DocOptions {
            path: &docx_path.to_string_lossy(),
            title: Some("AI & The Future of Work"),
            subtitle: Some("Research Report Based on aikillswhat.com"),
            author: Some("Phantom Agent"),
            markdown: None,
            source_md: Some(&md_path.to_string_lossy()),
            chapter_page_breaks: true,
            open_after: false,
        })
        .expect("create_docx failed");
        println!("DOCX test -> {docx_res}");
        assert!(docx_path.is_file());

        let unzip_dir = tmp.join("unzipped_docx");
        let uz = unzip_file(
            &docx_path.to_string_lossy(),
            Some(&unzip_dir.to_string_lossy()),
        )
        .expect("unzip_file failed");
        assert!(uz.contains("Extracted 5 files"));
        let doc_xml = fs::read_to_string(unzip_dir.join("word").join("document.xml")).unwrap();
        assert!(doc_xml.contains("AI &amp; The Future of Work"));
        assert!(doc_xml.contains("<w:pageBreakBefore/>"));
        assert!(doc_xml.contains("<w:tbl>"));
        assert!(doc_xml.contains("Jobs Analyzed"));

        // 4. create_pdf from source_md
        let pdf_res = create_pdf(DocOptions {
            path: &pdf_path.to_string_lossy(),
            title: Some("AI & The Future of Work"),
            subtitle: Some("Research Report Based on aikillswhat.com"),
            author: Some("Phantom Agent"),
            markdown: None,
            source_md: Some(&md_path.to_string_lossy()),
            chapter_page_breaks: true,
            open_after: false,
        })
        .expect("create_pdf failed");
        println!("PDF test -> {pdf_res}");
        let pdf_bytes = fs::read(&pdf_path).unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-"));
        assert!(pdf_bytes.len() > 2000);

        // 5. create_midi (30-second 140 BPM multi-track hard 808 trap beat)
        let tracks = json!([
            {
                "name": "808 Bass",
                "channel": 0,
                "program": 38,
                "loop_beats": 8.0,
                "total_beats": 70.0,
                "notes": [
                    {"pitch": "C2", "start": 0.0, "duration": 1.5, "velocity": 124},
                    {"pitch": "C2", "start": 2.5, "duration": 1.0, "velocity": 118},
                    {"pitch": "G#1", "start": 4.0, "duration": 2.0, "velocity": 122},
                    {"pitch": "G1", "start": 6.5, "duration": 1.5, "velocity": 120}
                ]
            },
            {
                "name": "Trap Drums",
                "channel": 9,
                "loop_beats": 4.0,
                "total_beats": 70.0,
                "notes": [
                    {"pitch": 36, "start": 0.0, "duration": 0.25, "velocity": 127},
                    {"pitch": 39, "start": 2.0, "duration": 0.25, "velocity": 120},
                    {"pitch": 42, "start": 0.0, "duration": 0.2, "velocity": 95},
                    {"pitch": 42, "start": 0.5, "duration": 0.2, "velocity": 85},
                    {"pitch": 42, "start": 1.0, "duration": 0.2, "velocity": 95},
                    {"pitch": 42, "start": 1.5, "duration": 0.2, "velocity": 85}
                ]
            }
        ]);
        let midi_res = create_midi(&midi_path.to_string_lossy(), 140.0, &tracks, false)
            .expect("create_midi failed");
        println!("MIDI test -> {midi_res}");
        let midi_bytes = fs::read(&midi_path).unwrap();
        assert!(midi_bytes.starts_with(b"MThd"));
        assert!(midi_res.contains("30.0s"));

        // 6. list_windows, resolve_path user dirs, take_screenshot & run_command + safety blocklist
        let wins = list_windows().expect("list_windows failed");
        assert!(wins.contains("[Open Windows"));
        let desk = resolve_path("Desktop", None).expect("resolve Desktop failed");
        assert!(desk.ends_with("Desktop"));
        let shot_path = tmp.join("crop_shot.png");
        let shot_res = take_screenshot(
            Some(&shot_path.to_string_lossy()),
            Some([100.0, 100.0, 400.0, 400.0]),
            None,
        )
        .expect("take_screenshot failed");
        println!("Screenshot test -> {shot_res}");
        assert!(shot_path.is_file());
        let cmd_out = run_command("Write-Output 'PHANTOM_OK'", None, 10).expect("run_command failed");
        assert!(cmd_out.contains("PHANTOM_OK"));
        assert!(run_command("format c: /q", None, 5).is_err());

        let _ = fs::remove_dir_all(&tmp);
    }
}

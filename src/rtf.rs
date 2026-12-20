use core::fmt::Write;

use crate::config::FontConfig;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ListKind {
    Unordered,
    Ordered,
}

#[derive(Clone, Copy)]
pub(crate) struct StyleState {
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) underline: bool,
    pub(crate) strike: bool,
    pub(crate) code: bool,
    pub(crate) kbd: bool,
    pub(crate) pre: bool,
    pub(crate) heading: u8,
    pub(crate) blockquote: bool,
    pub(crate) link: bool,
    list_kind: Option<ListKind>,
    list_index: u32,
}

impl Default for StyleState {
    fn default() -> Self {
        Self {
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            code: false,
            kbd: false,
            pre: false,
            heading: 0,
            blockquote: false,
            link: false,
            list_kind: None,
            list_index: 0,
        }
    }
}

struct TagFrame {
    name: String,
    prev: StyleState,
    is_block: bool,
    skip_content: bool,
}

pub(crate) struct RtfBuilder {
    out: String,
    dark: bool,
    base_half_pt: u32,
    code_half_pt: u32,
    base_bold: bool,
    base_italic: bool,
    at_par_start: bool,
    just_emitted_bullet: bool,
    pending_space: bool,
    pub(crate) state: StyleState,
    active_bold: bool,
    active_italic: bool,
    active_underline: bool,
    active_strike: bool,
    active_code: bool,
    active_kbd: bool,
    active_heading: u8,
    active_blockquote: bool,
    active_link: bool,
    active_pre: bool,
}

impl RtfBuilder {
    pub(crate) fn new(dark: bool, font: &FontConfig) -> Self {
        let base_half_pt = (font.size_pt.clamp(8, 36) * 2) as u32;
        let code_half_pt = ((font.size_pt - 1).clamp(8, 36) * 2) as u32;

        let mut out = String::with_capacity(2048);
        // Header: UTF-16 Unicode escapes with \uc1, \rtldoc, \fcharset1 (DEFAULT_CHARSET) for clean shaping
        out.push_str("{\\rtf1\\ansi\\deff0\\uc1\\rtldoc{\\fonttbl{\\f0\\fnil\\fcharset1 ");
        for ch in font.name.chars() {
            emit_rtf_char_to(&mut out, ch);
        }
        out.push_str(";}}{\\colortbl;");
        if dark {
            // cf1: default text, cf2: inline code fg, cf3: code/kbd bg, cf4: pre text, cf5: accent, cf6: muted
            out.push_str(
                "\\red243\\green243\\blue243;\
                 \\red156\\green220\\blue254;\
                 \\red48\\green48\\blue54;\
                 \\red212\\green212\\blue212;\
                 \\red130\\green170\\blue255;\
                 \\red170\\green170\\blue176;",
            );
        } else {
            out.push_str(
                "\\red24\\green24\\blue24;\
                 \\red163\\green21\\blue21;\
                 \\red235\\green236\\blue240;\
                 \\red36\\green41\\blue47;\
                 \\red9\\green105\\blue218;\
                 \\red87\\green96\\blue106;",
            );
        }
        out.push_str("}\n");

        let mut b = Self {
            out,
            dark,
            base_half_pt,
            code_half_pt,
            base_bold: font.bold,
            base_italic: font.italic,
            at_par_start: true,
            just_emitted_bullet: false,
            pending_space: false,
            state: StyleState::default(),
            active_bold: false,
            active_italic: false,
            active_underline: false,
            active_strike: false,
            active_code: false,
            active_kbd: false,
            active_heading: 0,
            active_blockquote: false,
            active_link: false,
            active_pre: false,
        };
        b.start_paragraph(false);
        b
    }

    pub(crate) fn start_paragraph(&mut self, pre_block: bool) {
        self.reset_inline_styles();
        if pre_block {
            // Code block: RTL, right-aligned, configured font, subtle indent & highlight
            let _ = write!(
                self.out,
                "\\pard\\rtlpar\\qr\\li200\\ri200\\sb60\\sa60\\f0\\fs{}\\cf4\\highlight3",
                self.code_half_pt
            );
            if self.base_bold {
                self.out.push_str("\\b");
                self.active_bold = true;
            }
            if self.base_italic {
                self.out.push_str("\\i");
                self.active_italic = true;
            }
            self.out.push(' ');
        } else if self.state.blockquote {
            let _ = write!(
                self.out,
                "\\pard\\rtlpar\\qr\\li180\\ri360\\sb40\\sa40\\f0\\fs{}\\cf6\\i",
                self.base_half_pt
            );
            self.active_italic = true;
            if self.base_bold {
                self.out.push_str("\\b");
                self.active_bold = true;
            }
            self.out.push(' ');
        } else {
            let _ = write!(
                self.out,
                "\\pard\\rtlpar\\qr\\li160\\ri160\\sb40\\sa40\\f0\\fs{}\\cf1",
                self.base_half_pt
            );
            if self.base_bold {
                self.out.push_str("\\b");
                self.active_bold = true;
            }
            if self.base_italic {
                self.out.push_str("\\i");
                self.active_italic = true;
            }
            self.out.push(' ');
        }
        self.active_pre = pre_block;
        self.at_par_start = true;
        self.just_emitted_bullet = false;
        self.pending_space = false;
    }

    pub(crate) fn new_paragraph(&mut self) {
        if self.just_emitted_bullet {
            self.just_emitted_bullet = false;
            return;
        }
        if !self.at_par_start {
            self.reset_inline_styles();
            self.out.push_str("\\par\n");
            self.start_paragraph(self.state.pre);
        } else if self.state.pre != self.active_pre || self.state.blockquote != self.active_blockquote {
            self.start_paragraph(self.state.pre);
        }
    }

    pub(crate) fn line_break(&mut self) {
        if self.state.pre {
            self.out.push_str("\\line ");
        } else if self.at_par_start {
            self.out.push_str("\\par\n");
            self.start_paragraph(false);
        } else {
            self.out.push_str("\\line ");
            self.at_par_start = true;
            self.pending_space = false;
        }
    }

    fn reset_inline_styles(&mut self) {
        if self.active_bold && !self.base_bold {
            self.out.push_str("\\b0");
            self.active_bold = false;
        }
        if self.active_italic && !self.state.blockquote && !self.base_italic {
            self.out.push_str("\\i0");
            self.active_italic = false;
        }
        if self.active_underline {
            self.out.push_str("\\ul0");
            self.active_underline = false;
        }
        if self.active_strike {
            self.out.push_str("\\strike0");
            self.active_strike = false;
        }
        if self.active_code || self.active_kbd {
            self.out.push_str("\\highlight0\\f0\\rtlch");
            if !self.active_pre {
                let _ = write!(self.out, "\\fs{}\\cf1", self.base_half_pt);
            }
            self.active_code = false;
            self.active_kbd = false;
        }
        if self.active_heading != 0 || self.active_link {
            let _ = write!(self.out, "\\fs{}\\cf1", self.base_half_pt);
            self.active_heading = 0;
            self.active_link = false;
        }
        if self.active_blockquote {
            self.active_blockquote = false;
        }
    }

    fn sync_inline_styles(&mut self, run_has_rtl: bool) {
        if self.state.pre {
            let want_bold = self.state.bold || self.base_bold;
            let want_italic = self.state.italic || self.base_italic;
            let mut changed = false;
            if want_bold != self.active_bold {
                self.out.push_str(if want_bold { "\\b" } else { "\\b0" });
                self.active_bold = want_bold;
                changed = true;
            }
            if want_italic != self.active_italic {
                self.out.push_str(if want_italic { "\\i" } else { "\\i0" });
                self.active_italic = want_italic;
                changed = true;
            }
            if changed {
                self.out.push(' ');
            }
            return;
        }

        let want_kbd = self.state.kbd;
        let want_code = self.state.code && !want_kbd;
        let want_heading = self.state.heading;
        let want_link = self.state.link && !want_code && !want_kbd;
        let want_bold = self.state.bold || self.base_bold || want_kbd || want_heading > 0;
        let want_italic = self.state.italic || self.base_italic || self.state.blockquote;
        let want_underline = self.state.underline || want_link;
        let want_strike = self.state.strike;

        let mut changed = false;

        if want_kbd != self.active_kbd || want_code != self.active_code {
            if want_kbd {
                let _ = write!(
                    self.out,
                    "\\f0\\fs{}\\cf5\\highlight3",
                    self.code_half_pt
                );
                if !run_has_rtl {
                    self.out.push_str("\\ltrch");
                }
            } else if want_code {
                let _ = write!(
                    self.out,
                    "\\f0\\fs{}\\cf2\\highlight3",
                    self.code_half_pt
                );
                if !run_has_rtl {
                    self.out.push_str("\\ltrch");
                }
            } else {
                let size = heading_size(want_heading, self.base_half_pt);
                let cf = if want_heading > 0 || want_link {
                    5
                } else if self.state.blockquote {
                    6
                } else {
                    1
                };
                let _ = write!(self.out, "\\highlight0\\f0\\fs{size}\\cf{cf}\\rtlch");
            }
            self.active_kbd = want_kbd;
            self.active_code = want_code;
            self.active_heading = want_heading;
            self.active_link = want_link;
            changed = true;
        } else if want_heading != self.active_heading || want_link != self.active_link {
            let size = heading_size(want_heading, self.base_half_pt);
            let cf = if want_heading > 0 || want_link {
                5
            } else if self.state.blockquote {
                6
            } else {
                1
            };
            let _ = write!(self.out, "\\fs{size}\\cf{cf}");
            self.active_heading = want_heading;
            self.active_link = want_link;
            changed = true;
        }

        if want_bold != self.active_bold {
            self.out.push_str(if want_bold { "\\b" } else { "\\b0" });
            self.active_bold = want_bold;
            changed = true;
        }
        if want_italic != self.active_italic {
            self.out.push_str(if want_italic { "\\i" } else { "\\i0" });
            self.active_italic = want_italic;
            changed = true;
        }
        if want_underline != self.active_underline {
            self.out.push_str(if want_underline { "\\ul" } else { "\\ul0" });
            self.active_underline = want_underline;
            changed = true;
        }
        if want_strike != self.active_strike {
            self.out.push_str(if want_strike { "\\strike" } else { "\\strike0" });
            self.active_strike = want_strike;
            changed = true;
        }

        if changed {
            self.out.push(' ');
        }
    }

    pub(crate) fn push_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }

        if self.state.pre {
            self.sync_inline_styles(false);
            let mut chars = text.chars().peekable();
            while let Some(ch) = chars.next() {
                match ch {
                    '\r' => {
                        if chars.peek() == Some(&'\n') {
                            chars.next();
                        }
                        self.out.push_str("\\line ");
                    }
                    '\n' => self.out.push_str("\\line "),
                    '\t' => self.out.push_str("    "),
                    _ => self.emit_rtf_char(ch),
                }
            }
            self.at_par_start = false;
            return;
        }

        // Collapse whitespace outside <pre>
        let mut collapsed = String::with_capacity(text.len());
        let mut has_non_ws = false;
        let mut ends_with_ws = false;
        for ch in text.chars() {
            if matches!(ch, ' ' | '\t' | '\r' | '\n') {
                if !self.at_par_start || has_non_ws {
                    if !collapsed.ends_with(' ') && (!self.pending_space || has_non_ws) {
                        collapsed.push(' ');
                    }
                    ends_with_ws = true;
                }
            } else {
                collapsed.push(ch);
                has_non_ws = true;
                ends_with_ws = false;
            }
        }

        if !has_non_ws {
            if ends_with_ws && !self.at_par_start {
                self.pending_space = true;
            }
            return;
        }

        if ends_with_ws && collapsed.ends_with(' ') {
            collapsed.pop();
        }

        let has_rtl = collapsed.chars().any(is_rtl_char);
        if self.pending_space && !self.at_par_start && !collapsed.starts_with(' ') {
            self.out.push(' ');
        }
        self.pending_space = false;
        self.sync_inline_styles(has_rtl);

        for ch in collapsed.chars() {
            self.emit_rtf_char(ch);
        }
        self.at_par_start = false;
        self.just_emitted_bullet = false;
        self.pending_space = ends_with_ws;
    }

    pub(crate) fn push_literal_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let has_rtl = text.chars().any(is_rtl_char);
        if self.pending_space && !self.at_par_start && !text.starts_with(' ') {
            self.out.push(' ');
        }
        self.pending_space = false;
        self.sync_inline_styles(has_rtl);
        for ch in text.chars() {
            self.emit_rtf_char(ch);
        }
        self.at_par_start = false;
        self.just_emitted_bullet = false;
    }

    fn emit_rtf_char(&mut self, ch: char) {
        emit_rtf_char_to(&mut self.out, ch);
    }

    pub(crate) fn finish(mut self) -> Vec<u8> {
        let _ = self.dark;
        self.reset_inline_styles();
        self.out.push('}');
        self.out.into_bytes()
    }
}

fn emit_rtf_char_to(out: &mut String, ch: char) {
    match ch {
        '\\' => out.push_str("\\\\"),
        '{' => out.push_str("\\{"),
        '}' => out.push_str("\\}"),
        '\u{00A0}' => out.push_str("\\~"),
        c if c.is_ascii() => out.push(c),
        c => {
            let mut buf = [0u16; 2];
            for unit in c.encode_utf16(&mut buf) {
                let _ = write!(out, "\\u{}?", *unit as i16);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HtmlKind {
    PlainWrapper,
    CodeBlock,
    RichRendered,
}

fn heading_size(level: u8, base_half_pt: u32) -> u32 {
    match level {
        1 => base_half_pt + 12,
        2 => base_half_pt + 8,
        3 => base_half_pt + 6,
        4..=6 => base_half_pt + 4,
        _ => base_half_pt,
    }
}

fn is_rtl_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF
    )
}

pub fn plain_utf16_to_rtf(utf16: &[u16], dark: bool, font: &FontConfig) -> Vec<u8> {
    let text = String::from_utf16_lossy(utf16);
    crate::md::markdown_to_rtf(text.trim_end_matches('\0'), dark, font)
}

pub fn classify_html_markup(raw: &[u8]) -> HtmlKind {
    let (_, fragment) = extract_html_parts(raw);
    let lower = fragment.to_ascii_lowercase();
    const RICH_RENDERED: &[&str] = &[
        "<h1", "<h2", "<h3", "<h4", "<h5", "<h6", "<strong", "<b>", "<b ", "<em", "<i>", "<i ",
        "<ul", "<ol", "<li", "<blockquote", "<table",
    ];
    if RICH_RENDERED.iter().any(|tag| lower.contains(tag)) {
        return HtmlKind::RichRendered;
    }
    if (lower.contains("<pre") || lower.contains("<code"))
        && !lower.contains("language-markdown")
        && !lower.contains("language-md")
    {
        return HtmlKind::CodeBlock;
    }
    HtmlKind::PlainWrapper
}

pub fn cf_html_to_rtf(raw: &[u8], dark: bool, font: &FontConfig) -> Vec<u8> {
    let (prefix_html, fragment) = extract_html_parts(raw);

    let mut b = RtfBuilder::new(dark, font);
    let mut stack: Vec<TagFrame> = Vec::new();

    // First process ancestor open tags before <!--StartFragment--> (without emitting text)
    if !prefix_html.is_empty() {
        process_html_tokens(&prefix_html, &mut b, &mut stack, false);
        if b.state.pre != b.active_pre || b.state.blockquote != b.active_blockquote {
            b.start_paragraph(b.state.pre);
        }
    }

    process_html_tokens(&fragment, &mut b, &mut stack, true);
    b.finish()
}

pub fn sanitize_external_rtf(raw: &[u8], dark: bool) -> Vec<u8> {
    let input = String::from_utf8_lossy(raw);
    let mut out = String::with_capacity(input.len() + 64);
    let bytes = input.as_bytes();
    let mut i = 0usize;
    let mut injected_rtldoc = false;

    while i < bytes.len() {
        if bytes[i] != b'\\' {
            let start = i;
            while i < bytes.len() && bytes[i] != b'\\' {
                i += 1;
            }
            out.push_str(&input[start..i]);
            continue;
        }

        // Handle escaped single symbols (\\, \{, \}, \~, \-, \_, \', \*, \r, \n)
        if i + 1 >= bytes.len() {
            out.push('\\');
            break;
        }
        let next = bytes[i + 1];
        if !next.is_ascii_alphabetic() {
            let end = if next == b'\'' {
                (i + 4).min(bytes.len())
            } else {
                i + 2
            };
            out.push_str(&input[i..end]);
            i = end;
            continue;
        }

        // Parse control word name and optional numeric parameter
        let word_start = i + 1;
        let mut word_end = word_start;
        while word_end < bytes.len() && bytes[word_end].is_ascii_alphabetic() {
            word_end += 1;
        }
        let word = &input[word_start..word_end];

        let param_start = word_end;
        let mut param_end = param_start;
        if param_end < bytes.len() && (bytes[param_end] == b'-' || bytes[param_end].is_ascii_digit())
        {
            param_end += 1;
            while param_end < bytes.len() && bytes[param_end].is_ascii_digit() {
                param_end += 1;
            }
        }
        let has_space_delim = param_end < bytes.len() && bytes[param_end] == b' ';
        let token_end = param_end + usize::from(has_space_delim);

        match word {
            "rtf" => {
                out.push_str(&input[i..token_end]);
                if !injected_rtldoc {
                    out.push_str("\\rtldoc");
                    injected_rtldoc = true;
                }
            }
            "ltrdoc" => {
                if !injected_rtldoc {
                    out.push_str("\\rtldoc");
                    if has_space_delim {
                        out.push(' ');
                    }
                    injected_rtldoc = true;
                }
            }
            "rtldoc" => {
                out.push_str("\\rtldoc");
                if has_space_delim {
                    out.push(' ');
                }
                injected_rtldoc = true;
            }
            "ltrpar" => {
                out.push_str("\\rtlpar");
                if has_space_delim {
                    out.push(' ');
                }
            }
            "ql" | "qc" | "qj" => {
                out.push_str("\\qr");
                if has_space_delim {
                    out.push(' ');
                }
            }
            "pard" => {
                out.push_str("\\pard\\rtlpar\\qr");
                if has_space_delim {
                    out.push(' ');
                }
            }
            "highlight" | "cb" => {
                // Avoid light highlight boxes clashes in dark mode; keep \highlight0 / \cb0
                if !dark || &input[param_start..param_end] == "0" {
                    out.push_str(&input[i..token_end]);
                }
            }
            "colortbl" => {
                // Rewrite color table entries so text remains legible against active theme
                out.push_str("\\colortbl");
                if has_space_delim {
                    out.push(' ');
                }
                i = token_end;
                let tbl_start = i;
                let mut depth = 1i32;
                while i < bytes.len() && depth > 0 {
                    match bytes[i] {
                        b'\\' if i + 1 < bytes.len() => i += 2,
                        b'{' => {
                            depth += 1;
                            i += 1;
                        }
                        b'}' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                            i += 1;
                        }
                        _ => i += 1,
                    }
                }
                remap_colortbl(&input[tbl_start..i], dark, &mut out);
                continue;
            }
            _ => out.push_str(&input[i..token_end]),
        }

        i = token_end;
    }

    out.into_bytes()
}

fn remap_colortbl(tbl: &str, dark: bool, out: &mut String) {
    for (idx, part) in tbl.split(';').enumerate() {
        if idx > 0 {
            out.push(';');
        }
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let (Some(r), Some(g), Some(b)) = (
            parse_rgb_component(trimmed, "\\red"),
            parse_rgb_component(trimmed, "\\green"),
            parse_rgb_component(trimmed, "\\blue"),
        ) {
            let luma = (299 * r + 587 * g + 114 * b) / 1000;
            let (nr, ng, nb) = if dark && luma < 120 {
                if r.max(g).max(b) < 60 {
                    (243, 243, 243)
                } else {
                    (
                        r + (255 - r) * 55 / 100,
                        g + (255 - g) * 55 / 100,
                        b + (255 - b) * 55 / 100,
                    )
                }
            } else if !dark && luma > 205 {
                (r * 45 / 100, g * 45 / 100, b * 45 / 100)
            } else {
                (r, g, b)
            };
            let _ = write!(out, "\\red{nr}\\green{ng}\\blue{nb}");
        } else {
            out.push_str(part);
        }
    }
}

fn parse_rgb_component(entry: &str, key: &str) -> Option<u32> {
    let pos = entry.find(key)?;
    let rest = &entry[pos + key.len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u32>().ok().map(|v| v.min(255))
}

fn extract_html_parts(raw: &[u8]) -> (String, String) {
    let header_slice = &raw[..raw.len().min(512)];
    let header = String::from_utf8_lossy(header_slice);
    let start_html = parse_header_offset(&header, "StartHTML:");
    let start_frag = parse_header_offset(&header, "StartFragment:");
    let end_frag = parse_header_offset(&header, "EndFragment:");

    if let (Some(sf), Some(ef)) = (start_frag, end_frag) {
        if sf <= ef && ef <= raw.len() {
            let sh = start_html.unwrap_or(0).min(sf);
            let prefix = String::from_utf8_lossy(&raw[sh..sf]).into_owned();
            let frag = String::from_utf8_lossy(&raw[sf..ef]).into_owned();
            return (prefix, frag);
        }
    }

    let text = String::from_utf8_lossy(raw);
    if let Some(sf_marker) = text.find("<!--StartFragment-->") {
        let sf = sf_marker + "<!--StartFragment-->".len();
        let ef = text[sf..]
            .find("<!--EndFragment-->")
            .map(|rel| sf + rel)
            .unwrap_or(text.len());
        return (text[..sf_marker].to_owned(), text[sf..ef].to_owned());
    }

    (String::new(), text.into_owned())
}

fn parse_header_offset(header: &str, key: &str) -> Option<usize> {
    let pos = header.find(key)?;
    let rest = &header[pos + key.len()..];
    let digits: String = rest
        .chars()
        .skip_while(|c| c.is_ascii_whitespace())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse::<usize>().ok()
}

fn process_html_tokens(
    html: &str,
    b: &mut RtfBuilder,
    stack: &mut Vec<TagFrame>,
    emit_text: bool,
) {
    let mut rest = html;
    while !rest.is_empty() {
        if let Some(lt) = rest.find('<') {
            if lt > 0 && emit_text && !is_skipping(stack) {
                let decoded = decode_entities(&rest[..lt]);
                b.push_text(&decoded);
            }
            let after_lt = &rest[lt + 1..];
            if after_lt.starts_with("!--") {
                if let Some(end_c) = after_lt.find("-->") {
                    rest = &after_lt[end_c + 3..];
                } else {
                    break;
                }
                continue;
            }
            if let Some(gt) = find_tag_end(after_lt) {
                let tag_body = &after_lt[..gt];
                handle_tag(tag_body, b, stack, emit_text);
                rest = &after_lt[gt + 1..];
            } else {
                break;
            }
        } else {
            if emit_text && !is_skipping(stack) {
                let decoded = decode_entities(rest);
                b.push_text(&decoded);
            }
            break;
        }
    }
}

fn find_tag_end(s: &str) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (i, &byte) in s.as_bytes().iter().enumerate() {
        match quote {
            Some(q) if byte == q => quote = None,
            None if byte == b'"' || byte == b'\'' => quote = Some(byte),
            None if byte == b'>' => return Some(i),
            _ => {}
        }
    }
    None
}

fn is_skipping(stack: &[TagFrame]) -> bool {
    stack.iter().any(|f| f.skip_content)
}

fn handle_tag(raw_tag: &str, b: &mut RtfBuilder, stack: &mut Vec<TagFrame>, emit_text: bool) {
    let trimmed = raw_tag.trim();
    if trimmed.is_empty() || trimmed.starts_with('!') || trimmed.starts_with('?') {
        return;
    }

    if let Some(closing) = trimmed.strip_prefix('/') {
        let name = closing
            .split(|c: char| c.is_ascii_whitespace())
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if let Some(pos) = stack.iter().rposition(|f| f.name == name) {
            let mut is_block = false;
            while stack.len() > pos {
                if let Some(frame) = stack.pop() {
                    if frame.is_block {
                        is_block = true;
                    }
                    b.state = frame.prev;
                }
            }
            if emit_text && is_block {
                b.new_paragraph();
            }
        }
        return;
    }

    let self_closing = trimmed.ends_with('/');
    let body = trimmed.strip_suffix('/').unwrap_or(trimmed);
    let mut split_idx = body.len();
    for (i, ch) in body.char_indices() {
        if ch.is_ascii_whitespace() {
            split_idx = i;
            break;
        }
    }
    let name = body[..split_idx].to_ascii_lowercase();
    let attrs = &body[split_idx..];

    if name == "br" {
        if emit_text && !is_skipping(stack) {
            b.line_break();
        }
        return;
    }
    if name == "hr" {
        if emit_text && !is_skipping(stack) {
            b.new_paragraph();
            b.push_text("────────────────");
            b.new_paragraph();
        }
        return;
    }
    if matches!(name.as_str(), "img" | "meta" | "link" | "input" | "col" | "wbr") {
        return;
    }

    let prev = b.state;
    let skip_content = matches!(name.as_str(), "head" | "style" | "script" | "svg" | "noscript");
    let mut is_block = false;

    match name.as_str() {
        "b" | "strong" => b.state.bold = true,
        "i" | "em" => b.state.italic = true,
        "u" | "ins" => b.state.underline = true,
        "s" | "strike" | "del" => b.state.strike = true,
        "code" | "tt" | "samp" | "var" => b.state.code = true,
        "kbd" => b.state.kbd = true,
        "pre" => {
            is_block = true;
            if emit_text {
                b.new_paragraph();
            }
            b.state.pre = true;
            if emit_text {
                b.start_paragraph(true);
            }
        }
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
            is_block = true;
            if emit_text {
                b.new_paragraph();
            }
            b.state.heading = name.as_bytes()[1] - b'0';
            b.state.bold = true;
        }
        "blockquote" => {
            is_block = true;
            if emit_text {
                b.new_paragraph();
            }
            b.state.blockquote = true;
            if emit_text {
                b.start_paragraph(false);
            }
        }
        "ul" => {
            is_block = true;
            if emit_text {
                b.new_paragraph();
            }
            b.state.list_kind = Some(ListKind::Unordered);
            b.state.list_index = 0;
        }
        "ol" => {
            is_block = true;
            if emit_text {
                b.new_paragraph();
            }
            b.state.list_kind = Some(ListKind::Ordered);
            b.state.list_index = 0;
        }
        "li" => {
            is_block = true;
            if emit_text {
                b.new_paragraph();
                // Increment counter on parent list frame if present
                let mut prefix = String::from("• ");
                if let Some(list_frame) = stack
                    .iter_mut()
                    .rev()
                    .find(|f| f.name == "ol" || f.name == "ul")
                {
                    if list_frame.name == "ol" {
                        // Track current item index in b.state.list_index
                        b.state.list_index += 1;
                        prefix = format!("{}. ", b.state.list_index);
                    }
                }
                b.push_text(&prefix);
                b.just_emitted_bullet = true;
            }
        }
        "p" | "div" | "section" | "article" | "header" | "footer" | "tr" | "dt" | "dd" => {
            is_block = true;
            if emit_text {
                b.new_paragraph();
            }
        }
        "td" | "th" => {
            if emit_text && !b.at_par_start {
                b.push_text("  |  ");
            }
            if name == "th" {
                b.state.bold = true;
            }
        }
        _ => {}
    }

    apply_inline_css(attrs, &mut b.state);

    if !self_closing {
        // Keep updated ordered-list counter on current state for sibling <li> items
        let saved_prev = if name == "li" && prev.list_kind == Some(ListKind::Ordered) {
            let mut p = prev;
            p.list_index = b.state.list_index;
            p
        } else {
            prev
        };
        stack.push(TagFrame {
            name,
            prev: saved_prev,
            is_block,
            skip_content,
        });
    }
}

fn apply_inline_css(attrs: &str, state: &mut StyleState) {
    let lower = attrs.to_ascii_lowercase();
    let Some(style_pos) = lower.find("style") else {
        return;
    };
    let after = &lower[style_pos + 5..];
    let Some(eq) = after.find('=') else {
        return;
    };
    let val_part = after[eq + 1..].trim_start();
    let css = if let Some(rest) = val_part.strip_prefix('"') {
        rest.split('"').next().unwrap_or("")
    } else if let Some(rest) = val_part.strip_prefix('\'') {
        rest.split('\'').next().unwrap_or("")
    } else {
        ""
    };

    for decl in css.split(';') {
        let Some((prop, val)) = decl.split_once(':') else {
            continue;
        };
        let prop = prop.trim();
        let val = val.trim();
        match prop {
            "font-weight" => {
                if val.contains("bold") || val == "600" || val == "700" || val == "800" || val == "900" {
                    state.bold = true;
                }
            }
            "font-style" if val.contains("italic") => state.italic = true,
            "text-decoration" | "text-decoration-line" => {
                if val.contains("underline") {
                    state.underline = true;
                }
                if val.contains("line-through") {
                    state.strike = true;
                }
            }
            "font-family" => {
                if val.contains("mono")
                    || val.contains("consolas")
                    || val.contains("courier")
                    || val.contains("cascadia")
                    || val.contains("fira")
                    || val.contains("jetbrains")
                    || val.contains("menlo")
                {
                    state.code = true;
                }
            }
            _ => {}
        }
    }
}

fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';').filter(|&i| i <= 12) {
            let ent = &after[..semi];
            if let Some(ch) = resolve_entity(ent) {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

fn resolve_entity(ent: &str) -> Option<char> {
    match ent {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" | "#39" => Some('\''),
        "nbsp" => Some('\u{00A0}'),
        "ndash" => Some('–'),
        "mdash" => Some('—'),
        "laquo" => Some('«'),
        "raquo" => Some('»'),
        "hellip" => Some('…'),
        "bull" => Some('•'),
        "zwnj" => Some('\u{200C}'),
        "zwj" => Some('\u{200D}'),
        "rlm" => Some('\u{200F}'),
        "lrm" => Some('\u{200E}'),
        "copy" => Some('©'),
        "reg" => Some('®'),
        "trade" => Some('™'),
        _ if ent.starts_with("#x") || ent.starts_with("#X") => {
            u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32)
        }
        _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_cf_html_with_code_kbd_and_pre() {
        let cf_html = concat!(
            "Version:0.9\r\nStartHTML:0000000000\r\nEndHTML:0000000000\r\n",
            "<html><body><!--StartFragment-->",
            "<p>دستور <code>cargo build --release</code> را با <kbd>Ctrl+Shift+A</kbd> اجرا کنید.</p>",
            "<pre><code><span>fn</span> <span>main</span>() {\n    println!(\"ok\");\n}</code></pre>",
            "<ul><li><p>مورد اول</p></li></ul>",
            "<!--EndFragment--></body></html>"
        );
        let font = FontConfig::default();
        let rtf = String::from_utf8(cf_html_to_rtf(cf_html.as_bytes(), true, &font)).unwrap();
        assert!(rtf.starts_with("{\\rtf1"));
        assert!(rtf.contains(&format!("\\fcharset1 {};", font.name)));
        assert!(!rtf.contains("Consolas"));
        assert!(rtf.contains("\\rtlpar\\qr"));
        assert!(rtf.contains("\\f0\\fs24\\cf2\\highlight3\\ltrch cargo build --release"));
        assert!(rtf.contains("\\f0\\fs24\\cf5\\highlight3\\ltrch\\b Ctrl+Shift+A"));
        assert!(!rtf.contains("\\ltrpar"));
        assert!(!rtf.contains("\\ql"));
        assert!(rtf.contains("fn main() \\{\\line     println!(\"ok\");\\line \\}"));
        assert!(!rtf.contains("• \\par"));
    }

    #[test]
    fn converts_plain_utf16_with_persian_rtl() {
        let font = FontConfig::default();
        let utf16: Vec<u16> = "سلام\nخط دوم".encode_utf16().collect();
        let rtf = String::from_utf8(plain_utf16_to_rtf(&utf16, false, &font)).unwrap();
        assert!(rtf.contains("\\rtldoc"));
        assert!(rtf.contains("\\rtlpar\\qr"));
        assert!(rtf.contains("\\par\n"));
        assert!(rtf.contains("\\u1587?"));
    }

    #[test]
    fn sanitizes_external_rtf_to_rtl_and_dark_theme() {
        let raw = br"{\rtf1\ansi\ltrdoc{\colortbl ;\red0\green0\blue0;}\pard\ltrpar\ql\cf1 hello}";
        let out = String::from_utf8(sanitize_external_rtf(raw, true)).unwrap();
        assert!(out.contains("\\rtldoc"));
        assert!(!out.contains("\\ltrdoc"));
        assert!(!out.contains("\\ltrpar"));
        assert!(!out.contains("\\ql"));
        assert!(out.contains("\\rtlpar"));
        assert!(out.contains("\\qr"));
        assert!(out.contains("\\red243\\green243\\blue243;"));
    }
}


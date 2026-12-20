use crate::config::FontConfig;
use crate::rtf::RtfBuilder;

pub fn markdown_to_rtf(text: &str, dark: bool, font: &FontConfig) -> Vec<u8> {
    let mut b = RtfBuilder::new(dark, font);
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();

    let mut i = 0usize;
    let mut in_fence: Option<(char, usize)> = None;
    let mut fence_first_line = true;
    let mut prev_blank = true;
    let mut emitted_any = false;

    while i < lines.len() {
        let line = lines[i];

        if let Some((fence_ch, fence_len)) = in_fence {
            if is_closing_fence(line, fence_ch, fence_len) {
                in_fence = None;
                b.state.pre = false;
                b.new_paragraph();
                prev_blank = false;
                i += 1;
                continue;
            }
            if !fence_first_line {
                b.line_break();
            }
            fence_first_line = false;
            if !line.is_empty() {
                b.push_text(line);
            }
            emitted_any = true;
            prev_blank = false;
            i += 1;
            continue;
        }

        if let Some((fence_ch, fence_len)) = parse_opening_fence(line) {
            if emitted_any && !prev_blank {
                b.new_paragraph();
            }
            b.state.blockquote = false;
            b.state.pre = true;
            b.start_paragraph(true);
            in_fence = Some((fence_ch, fence_len));
            fence_first_line = true;
            emitted_any = true;
            prev_blank = false;
            i += 1;
            continue;
        }

        let trimmed = line.trim();
        if trimmed.is_empty() {
            if emitted_any && !prev_blank {
                b.new_paragraph();
                prev_blank = true;
            }
            i += 1;
            continue;
        }

        if emitted_any && !prev_blank {
            b.new_paragraph();
        }
        prev_blank = false;
        emitted_any = true;

        // GFM pipe table: current row has '|' and next line is a '| --- |' separator
        if i + 1 < lines.len() && line.contains('|') && is_table_separator(lines[i + 1]) {
            emit_table_row(&mut b, line, true);
            i += 2;
            while i < lines.len() {
                let row = lines[i];
                let rtrim = row.trim();
                if rtrim.is_empty()
                    || !row.contains('|')
                    || parse_opening_fence(row).is_some()
                    || parse_atx_heading(row).is_some()
                    || strip_blockquote_prefix(row).is_some()
                {
                    break;
                }
                b.new_paragraph();
                emit_table_row(&mut b, row, false);
                i += 1;
            }
            continue;
        }

        // Setext heading: single line underlined with === (H1) or --- (H2)
        if i + 1 < lines.len()
            && parse_atx_heading(line).is_none()
            && strip_blockquote_prefix(line).is_none()
            && parse_unordered_list(line).is_none()
            && parse_ordered_list(line).is_none()
            && !is_thematic_break(line)
        {
            if let Some(level) = parse_setext_underline(lines[i + 1]) {
                emit_heading(&mut b, level, trim_leading_bidi(line).trim());
                i += 2;
                continue;
            }
        }

        // Blockquote
        if let Some(quoted) = strip_blockquote_prefix(line) {
            b.state.blockquote = true;
            b.start_paragraph(false);
            render_block_inner(&mut b, quoted);
            b.state.blockquote = false;
            i += 1;
            continue;
        }

        render_block_inner(&mut b, line);
        i += 1;
    }

    b.finish()
}

pub fn looks_like_markdown(text: &str) -> bool {
    let mut list_lines = 0u32;
    for raw in text.lines().take(80) {
        let clean = trim_leading_bidi(raw);
        let line = clean.trim_start();
        if parse_opening_fence(raw).is_some()
            || parse_atx_heading(raw).is_some()
            || is_table_separator(raw)
            || line.starts_with("> ")
        {
            return true;
        }
        if parse_unordered_list(raw).is_some() || parse_ordered_list(raw).is_some() {
            list_lines += 1;
            if list_lines >= 2 {
                return true;
            }
        }
        if line.contains("**")
            || line.contains("~~")
            || has_inline_code_pair(line)
            || has_markdown_link(line)
        {
            return true;
        }
    }
    false
}

pub fn looks_like_strong_markdown(text: &str) -> bool {
    let mut signals = 0u32;
    for raw in text.lines().take(80) {
        let clean = trim_leading_bidi(raw);
        let line = clean.trim_start();
        if parse_opening_fence(raw).is_some() || is_table_separator(raw) {
            return true;
        }
        if let Some((level, _)) = parse_atx_heading(raw) {
            if level >= 2 {
                return true;
            }
            signals += 1;
        }
        if line.contains("**")
            || line.contains("~~")
            || has_markdown_link(line)
            || line.starts_with("- [ ] ")
            || line.starts_with("- [x] ")
            || line.starts_with("- [X] ")
        {
            return true;
        }
        if line.starts_with("> ")
            || parse_unordered_list(raw).is_some()
            || parse_ordered_list(raw).is_some()
            || has_inline_code_pair(line)
        {
            signals += 1;
            if signals >= 2 {
                return true;
            }
        }
    }
    false
}

fn trim_leading_bidi(mut s: &str) -> &str {
    while let Some(ch) = s.chars().next() {
        if matches!(
            ch,
            '\u{FEFF}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
        ) {
            s = &s[ch.len_utf8()..];
        } else {
            break;
        }
    }
    s
}

fn strip_leading_ws_and_bidi(mut s: &str) -> (usize, &str) {
    let mut spaces = 0usize;
    while let Some(ch) = s.chars().next() {
        if matches!(ch, ' ' | '\u{00A0}') {
            spaces += 1;
            s = &s[ch.len_utf8()..];
        } else if matches!(
            ch,
            '\u{FEFF}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
        ) {
            s = &s[ch.len_utf8()..];
        } else {
            break;
        }
    }
    (spaces, s)
}

fn emit_heading(b: &mut RtfBuilder, level: u8, content: &str) {
    let prev_h = b.state.heading;
    let prev_b = b.state.bold;
    b.state.heading = level;
    b.state.bold = true;
    render_inline(b, content);
    b.state.heading = prev_h;
    b.state.bold = prev_b;
}

fn parse_setext_underline(line: &str) -> Option<u8> {
    let t = trim_leading_bidi(line).trim();
    if t.len() < 2 {
        return None;
    }
    if t.bytes().all(|b| b == b'=') {
        Some(1)
    } else if t.bytes().all(|b| b == b'-') {
        Some(2)
    } else {
        None
    }
}

fn has_inline_code_pair(s: &str) -> bool {
    let Some(first) = s.find('`') else {
        return false;
    };
    s[first + 1..].contains('`')
}

fn has_markdown_link(s: &str) -> bool {
    let Some(open) = s.find('[') else {
        return false;
    };
    let rest = &s[open + 1..];
    rest.contains("](") && rest.contains(')')
}

fn render_block_inner(b: &mut RtfBuilder, line: &str) {
    if is_thematic_break(line) {
        b.push_literal_text("────────────────");
        return;
    }

    if let Some((level, content)) = parse_atx_heading(line) {
        emit_heading(b, level, content);
        return;
    }

    if let Some((indent_level, task_state, content)) = parse_unordered_list(line) {
        let prefix = match task_state {
            Some(true) => "☑ ",
            Some(false) => "☐ ",
            None => "• ",
        };
        let mut full_prefix = String::with_capacity(indent_level * 2 + 4);
        for _ in 0..indent_level.min(4) {
            full_prefix.push_str("  ");
        }
        full_prefix.push_str(prefix);
        b.push_text(&full_prefix);
        render_inline(b, content);
        return;
    }

    if let Some((indent_level, marker, content)) = parse_ordered_list(line) {
        let mut full_prefix = String::with_capacity(indent_level * 2 + marker.len() + 2);
        for _ in 0..indent_level.min(4) {
            full_prefix.push_str("  ");
        }
        full_prefix.push_str(marker);
        full_prefix.push(' ');
        b.push_text(&full_prefix);
        render_inline(b, content);
        return;
    }

    render_inline(b, line);
}

fn emit_table_row(b: &mut RtfBuilder, row: &str, header: bool) {
    let mut trimmed = row.trim();
    if let Some(rest) = trimmed.strip_prefix('|') {
        trimmed = rest;
    }
    if let Some(rest) = trimmed.strip_suffix('|') {
        trimmed = rest;
    }
    let prev_bold = b.state.bold;
    if header {
        b.state.bold = true;
    }
    for (idx, cell) in trimmed.split('|').enumerate() {
        if idx > 0 {
            b.push_literal_text("  |  ");
        }
        render_inline(b, cell.trim());
    }
    b.state.bold = prev_bold;
}

fn is_table_separator(line: &str) -> bool {
    let t = line.trim();
    if !t.contains('-') || !t.contains('|') {
        return false;
    }
    t.chars()
        .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
}

fn parse_opening_fence(line: &str) -> Option<(char, usize)> {
    let (leading_spaces, rest) = strip_leading_ws_and_bidi(line);
    if leading_spaces > 3 {
        return None;
    }
    let fence_ch = rest.chars().next()?;
    if fence_ch != '`' && fence_ch != '~' {
        return None;
    }
    let count = rest.chars().take_while(|&c| c == fence_ch).count();
    if count < 3 {
        return None;
    }
    let after = &rest[count..];
    // Backtick info strings cannot contain backticks per CommonMark
    if fence_ch == '`' && after.contains('`') {
        return None;
    }
    Some((fence_ch, count))
}

fn is_closing_fence(line: &str, fence_ch: char, min_len: usize) -> bool {
    let leading_spaces = line.bytes().take_while(|&b| b == b' ').count();
    if leading_spaces > 3 {
        return false;
    }
    let rest = &line[leading_spaces..];
    let count = rest.chars().take_while(|&c| c == fence_ch).count();
    count >= min_len && rest[count..].trim().is_empty()
}

fn is_thematic_break(line: &str) -> bool {
    let t = line.trim();
    let Some(first) = t.chars().next() else {
        return false;
    };
    if !matches!(first, '-' | '*' | '_') {
        return false;
    }
    let mut count = 0usize;
    for ch in t.chars() {
        if ch == first {
            count += 1;
        } else if ch != ' ' && ch != '\t' {
            return false;
        }
    }
    count >= 3
}

fn parse_atx_heading(line: &str) -> Option<(u8, &str)> {
    let (leading_spaces, rest) = strip_leading_ws_and_bidi(line);
    if leading_spaces > 3 {
        return None;
    }
    let hashes = rest.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let after = &rest[hashes..];
    let content = if let Some(first_ch) = after.chars().next() {
        if matches!(first_ch, ' ' | '\t' | '\u{00A0}') {
            after.trim_start_matches([' ', '\t', '\u{00A0}'])
        } else if hashes >= 2 && first_ch.is_alphabetic() {
            // Also accept `##heading` without space for level 2..=6
            after
        } else {
            return None;
        }
    } else {
        ""
    };

    // Strip optional closing ### sequence preceded by whitespace
    let trimmed = content.trim_end_matches([' ', '\t', '\u{00A0}']);
    let without_closing = trimmed.trim_end_matches('#');
    let clean = if without_closing.len() < trimmed.len()
        && (without_closing.is_empty() || without_closing.ends_with([' ', '\t', '\u{00A0}']))
    {
        without_closing.trim_end_matches([' ', '\t', '\u{00A0}'])
    } else {
        trimmed
    };
    Some((hashes as u8, clean))
}

fn strip_blockquote_prefix(line: &str) -> Option<&str> {
    let mut rest = line;
    let mut stripped = false;
    loop {
        let (spaces, after_sp) = strip_leading_ws_and_bidi(rest);
        if spaces > 3 {
            break;
        }
        if let Some(after_gt) = after_sp.strip_prefix('>') {
            stripped = true;
            rest = after_gt
                .strip_prefix(' ')
                .or_else(|| after_gt.strip_prefix('\u{00A0}'))
                .unwrap_or(after_gt);
        } else {
            break;
        }
    }
    stripped.then_some(rest)
}

fn parse_unordered_list(line: &str) -> Option<(usize, Option<bool>, &str)> {
    let (leading_spaces, rest) = strip_leading_ws_and_bidi(line);
    let first = rest.as_bytes().first().copied()?;
    if !matches!(first, b'-' | b'*' | b'+') {
        return None;
    }
    let after = &rest[1..];
    let content = after
        .strip_prefix(' ')
        .or_else(|| after.strip_prefix('\t'))
        .or_else(|| after.strip_prefix('\u{00A0}'))?;
    let indent_level = leading_spaces / 2;

    if let Some(task_body) = content.strip_prefix("[ ] ") {
        return Some((indent_level, Some(false), task_body));
    }
    if let Some(task_body) = content
        .strip_prefix("[x] ")
        .or_else(|| content.strip_prefix("[X] "))
    {
        return Some((indent_level, Some(true), task_body));
    }
    Some((indent_level, None, content))
}

fn parse_ordered_list(line: &str) -> Option<(usize, &str, &str)> {
    let (leading_spaces, rest) = strip_leading_ws_and_bidi(line);
    let digits = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits == 0 || digits > 9 {
        return None;
    }
    let punct = rest.as_bytes().get(digits).copied()?;
    if punct != b'.' && punct != b')' {
        return None;
    }
    let after = &rest[digits + 1..];
    let content = after
        .strip_prefix(' ')
        .or_else(|| after.strip_prefix('\t'))?;
    Some((leading_spaces / 2, &rest[..=digits], content))
}

fn render_inline(b: &mut RtfBuilder, s: &str) {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut plain_start = 0usize;

    while i < bytes.len() {
        let byte = bytes[i];

        // Non-ASCII UTF-8 lead byte: advance by whole character
        if !byte.is_ascii() {
            let ch_len = s[i..].chars().next().map_or(1, char::len_utf8);
            i += ch_len;
            continue;
        }

        // Backslash escape for ASCII punctuation
        if byte == b'\\' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_punctuation() {
            if plain_start < i {
                b.push_literal_text(&s[plain_start..i]);
            }
            b.push_literal_text(&s[i + 1..i + 2]);
            i += 2;
            plain_start = i;
            continue;
        }

        // Inline code: `...` or ``...``
        if byte == b'`' {
            let ticks = bytes[i..].iter().take_while(|&&c| c == b'`').count();
            if let Some(close_rel) = find_closing_backticks(&s[i + ticks..], ticks) {
                if plain_start < i {
                    b.push_literal_text(&s[plain_start..i]);
                }
                let raw_code = &s[i + ticks..i + ticks + close_rel];
                let code = trim_code_span_padding(raw_code);
                let prev_code = b.state.code;
                b.state.code = true;
                b.push_literal_text(code);
                b.state.code = prev_code;
                i = i + ticks + close_rel + ticks;
                plain_start = i;
                continue;
            }
            i += ticks;
            continue;
        }

        // Inline <kbd>...</kbd> or <br>
        if byte == b'<' {
            let rest = &s[i..];
            if let Some((tag_len, inner)) = parse_inline_kbd(rest) {
                if plain_start < i {
                    b.push_literal_text(&s[plain_start..i]);
                }
                let prev_kbd = b.state.kbd;
                b.state.kbd = true;
                b.push_literal_text(inner);
                b.state.kbd = prev_kbd;
                i += tag_len;
                plain_start = i;
                continue;
            }
            if let Some(br_len) = parse_inline_br(rest) {
                if plain_start < i {
                    b.push_literal_text(&s[plain_start..i]);
                }
                b.line_break();
                i += br_len;
                plain_start = i;
                continue;
            }
        }

        // Image: ![alt](url)
        if byte == b'!' && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
            if let Some((total_len, alt, url)) = parse_md_link(&s[i + 1..]) {
                if plain_start < i {
                    b.push_literal_text(&s[plain_start..i]);
                }
                let label = if alt.is_empty() { url } else { alt };
                render_inline(b, label);
                i += 1 + total_len;
                plain_start = i;
                continue;
            }
        }

        // Link: [label](url)
        if byte == b'[' {
            if let Some((total_len, label, url)) = parse_md_link(&s[i..]) {
                if plain_start < i {
                    b.push_literal_text(&s[plain_start..i]);
                }
                let prev_link = b.state.link;
                b.state.link = true;
                render_inline(b, if label.is_empty() { url } else { label });
                b.state.link = prev_link;
                i += total_len;
                plain_start = i;
                continue;
            }
        }

        // Strikethrough: ~~...~~
        if byte == b'~' && i + 1 < bytes.len() && bytes[i + 1] == b'~' {
            if let Some(close_rel) = find_closing_delim(s, i, "~~", false) {
                if plain_start < i {
                    b.push_literal_text(&s[plain_start..i]);
                }
                let prev_strike = b.state.strike;
                b.state.strike = true;
                render_inline(b, &s[i + 2..i + 2 + close_rel]);
                b.state.strike = prev_strike;
                i = i + 2 + close_rel + 2;
                plain_start = i;
                continue;
            }
            i += 2;
            continue;
        }

        // Emphasis / Bold: *** / ** / * / ___ / __ / _
        if byte == b'*' || byte == b'_' {
            let is_under = byte == b'_';
            let run_len = bytes[i..].iter().take_while(|&&c| c == byte).count().min(3);
            let mut matched = false;
            for len in (1..=run_len).rev() {
                let delim = match (is_under, len) {
                    (false, 3) => "***",
                    (false, 2) => "**",
                    (false, _) => "*",
                    (true, 3) => "___",
                    (true, 2) => "__",
                    (true, _) => "_",
                };
                if let Some(close_rel) = find_closing_delim(s, i, delim, is_under) {
                    if plain_start < i {
                        b.push_literal_text(&s[plain_start..i]);
                    }
                    let prev_bold = b.state.bold;
                    let prev_italic = b.state.italic;
                    match len {
                        3 => {
                            b.state.bold = true;
                            b.state.italic = true;
                        }
                        2 => b.state.bold = true,
                        _ => b.state.italic = true,
                    }
                    render_inline(b, &s[i + len..i + len + close_rel]);
                    b.state.bold = prev_bold;
                    b.state.italic = prev_italic;
                    i = i + len + close_rel + len;
                    plain_start = i;
                    matched = true;
                    break;
                }
            }
            if !matched {
                i += run_len.max(1);
            }
            continue;
        }

        i += 1;
    }

    if plain_start < bytes.len() {
        b.push_literal_text(&s[plain_start..]);
    }
}

fn find_closing_backticks(after_open: &str, ticks: usize) -> Option<usize> {
    let bytes = after_open.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let run = bytes[i..].iter().take_while(|&&c| c == b'`').count();
            if run == ticks {
                return Some(i);
            }
            i += run;
        } else {
            i += 1;
        }
    }
    None
}

fn trim_code_span_padding(raw: &str) -> &str {
    if raw.len() >= 2 && raw.starts_with(' ') && raw.ends_with(' ') {
        let inner = &raw[1..raw.len() - 1];
        if inner.bytes().any(|b| b != b' ') {
            return inner;
        }
    }
    raw
}

fn parse_inline_kbd(rest: &str) -> Option<(usize, &str)> {
    let bytes = rest.as_bytes();
    if bytes.len() < 11 || !bytes[..5].eq_ignore_ascii_case(b"<kbd>") {
        return None;
    }
    let after = &rest[5..];
    let ab = after.as_bytes();
    let mut i = 0usize;
    while i + 6 <= ab.len() {
        if ab[i] == b'<' && ab[i..i + 6].eq_ignore_ascii_case(b"</kbd>") {
            return Some((5 + i + 6, &after[..i]));
        }
        i += 1;
    }
    None
}

fn parse_inline_br(rest: &str) -> Option<usize> {
    let end = rest.find('>')?;
    if end > 6 {
        return None;
    }
    let inner = rest[1..end].trim();
    if inner.eq_ignore_ascii_case("br") || inner.eq_ignore_ascii_case("br/") {
        Some(end + 1)
    } else {
        None
    }
}

fn parse_md_link(s: &str) -> Option<(usize, &str, &str)> {
    if !s.starts_with('[') {
        return None;
    }
    let bytes = s.as_bytes();
    let mut i = 1usize;
    let mut bracket_depth = 1usize;
    let mut close_bracket = None;

    while i < bytes.len() {
        let b = bytes[i];
        if !b.is_ascii() {
            i += s[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        if b == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if b == b'`' {
            let ticks = bytes[i..].iter().take_while(|&&c| c == b'`').count();
            if let Some(rel) = find_closing_backticks(&s[i + ticks..], ticks) {
                i += ticks + rel + ticks;
                continue;
            }
            i += ticks;
            continue;
        }
        if b == b'[' {
            bracket_depth += 1;
        } else if b == b']' {
            bracket_depth -= 1;
            if bracket_depth == 0 {
                close_bracket = Some(i);
                break;
            }
        }
        i += 1;
    }

    let cb = close_bracket?;
    if bytes.get(cb + 1).copied() != Some(b'(') {
        return None;
    }

    let mut j = cb + 2;
    let mut paren_depth = 1usize;
    while j < bytes.len() {
        let b = bytes[j];
        if !b.is_ascii() {
            j += s[j..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        if b == b'\\' && j + 1 < bytes.len() {
            j += 2;
            continue;
        }
        if b == b'(' {
            paren_depth += 1;
        } else if b == b')' {
            paren_depth -= 1;
            if paren_depth == 0 {
                let label = &s[1..cb];
                let url = s[cb + 2..j].trim();
                return Some((j + 1, label, url));
            }
        }
        j += 1;
    }
    None
}

fn find_closing_delim(s: &str, open_idx: usize, delim: &str, is_underscore: bool) -> Option<usize> {
    let delim_len = delim.len();
    if open_idx + delim_len >= s.len() {
        return None;
    }

    // Underscore emphasis cannot open immediately after an alphanumeric char (e.g. foo_bar)
    if is_underscore {
        if let Some(prev) = s[..open_idx].chars().next_back() {
            if prev.is_alphanumeric() {
                return None;
            }
        }
    }

    let after_open = &s[open_idx + delim_len..];
    let first_inside = after_open.chars().next()?;
    if first_inside.is_whitespace() {
        return None;
    }

    let d_bytes = delim.as_bytes();
    let d_char = d_bytes[0];
    let bytes = after_open.as_bytes();
    let mut i = 0usize;

    while i + delim_len <= bytes.len() {
        let b = bytes[i];
        if !b.is_ascii() {
            i += after_open[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        if b == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if b == b'`' {
            let ticks = bytes[i..].iter().take_while(|&&c| c == b'`').count();
            if let Some(rel) = find_closing_backticks(&after_open[i + ticks..], ticks) {
                i += ticks + rel + ticks;
                continue;
            }
            i += ticks;
            continue;
        }
        if b == d_char {
            let run = bytes[i..].iter().take_while(|&&c| c == d_char).count();
            // Skip exact-mismatch runs unless closing inside nested ***
            if run >= delim_len && i > 0 {
                let prev_ch = after_open[..i].chars().next_back();
                let next_ch = after_open[i + delim_len..].chars().next();
                let prev_ok = prev_ch.is_some_and(|c| !c.is_whitespace());
                let under_ok = !is_underscore || !next_ch.is_some_and(|c| c.is_alphanumeric());
                if prev_ok && under_ok && (run == delim_len || (delim_len < 3 && run == 3)) {
                    return Some(i);
                }
            }
            i += run;
            continue;
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_markdown_headings_lists_code_links_and_quotes() {
        let md = concat!(
            "# عنوان اصلی\n\n",
            "این متن **ضخیم** و *مورب* و ~~خط‌خورده~~ و `cargo test` و <kbd>Esc</kbd> و [لینک](https://example.com) دارد.\n",
            "- مورد اول\n",
            "- [x] انجام‌شده\n",
            "> نقل قول فارسی\n\n",
            "```rust\nfn main() {}\n```\n",
            "| ستون ۱ | ستون ۲ |\n",
            "| --- | --- |\n",
            "| الف | ب |\n"
        );
        let font = FontConfig::default();
        let rtf = String::from_utf8(markdown_to_rtf(md, true, &font)).unwrap();
        assert!(rtf.contains("\\rtldoc"));
        assert!(!rtf.contains("\\ltrpar"));
        assert!(!rtf.contains("\\ql"));
        assert!(rtf.contains("\\fs38\\cf5\\b "));
        assert!(rtf.contains("\\b "));
        assert!(rtf.contains("\\i "));
        assert!(rtf.contains("\\strike "));
        assert!(rtf.contains("\\cf2\\highlight3\\ltrch cargo test"));
        assert!(rtf.contains("\\cf5\\highlight3\\ltrch\\b Esc"));
        assert!(rtf.contains("\\ul "));
        assert!(rtf.contains("fn main() \\{\\}"));
        assert!(rtf.contains("  |  "));
    }

    #[test]
    fn recognizes_heading2_variants_with_space_no_space_bidi_and_setext() {
        let md = concat!(
            "## عنوان دوم\n",
            "##بدون_فاصله\n",
            "\u{200F}##\u{00A0}با علامت جهت\n",
            "عنوان زیرخط‌دار\n",
            "---\n",
            "متن عادی"
        );
        let font = FontConfig::default();
        let rtf = String::from_utf8(markdown_to_rtf(md, true, &font)).unwrap();
        // Default 13pt (26 half-pt) + 8 = 34 half-pt (\fs34) for H2
        assert_eq!(rtf.matches("\\fs34\\cf5\\b ").count(), 4);
        assert!(!rtf.contains("##"));
    }

    #[test]
    fn preserves_plain_identifiers_with_underscores_and_math_stars() {
        let md = "متغیر my_variable_name و عبارت 2 * 3 * 4 بدون تغییر";
        let font = FontConfig::default();
        let rtf = String::from_utf8(markdown_to_rtf(md, false, &font)).unwrap();
        assert!(rtf.contains("my_variable_name"));
        assert!(rtf.contains("2 * 3 * 4"));
        assert!(!rtf.contains("\\i "));
    }

    #[test]
    fn detects_markdown_syntax() {
        assert!(looks_like_markdown("# Title\n\nSome **bold** text"));
        assert!(looks_like_markdown("\u{200F}## عنوان دوم"));
        assert!(looks_like_markdown("- item 1\n- item 2"));
        assert!(looks_like_strong_markdown("## عنوان دوم"));
        assert!(!looks_like_strong_markdown("# bash comment only"));
        assert!(!looks_like_markdown("این یک متن ساده فارسی بدون مارک‌داون است."));
    }
}

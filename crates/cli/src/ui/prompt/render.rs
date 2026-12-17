use super::super::colors::visible_width;
use super::style::{ClackOption, prompt_symbols};
use crossterm::{
    cursor, execute,
    terminal::{self, Clear, ClearType},
};
use std::io::{self, Write};

pub(super) fn flush_frame_lines(stdout: &mut io::Stdout, lines: &[String]) -> io::Result<usize> {
    for line in lines {
        write!(stdout, "{}\r\n", line)?;
    }
    stdout.flush()?;
    Ok(lines.len())
}

pub(super) fn render_clack_text_frame(
    stdout: &mut io::Stdout,
    message: &str,
    value: &str,
    placeholder: &str,
    is_password: bool,
) -> io::Result<usize> {
    let sym = prompt_symbols();
    let mut lines: Vec<String> = Vec::with_capacity(4);
    lines.push(format!(
        "  \x1b[36m{}\x1b[0m  \x1b[1;97m{message}\x1b[0m",
        sym.step_active
    ));

    let input_display = if value.is_empty() {
        if placeholder.is_empty() {
            format!("\x1b[36m{}\x1b[0m", sym.cursor)
        } else {
            format!("\x1b[36m{}\x1b[90m{placeholder}\x1b[0m", sym.cursor)
        }
    } else if is_password {
        let masked = sym.password_mask.to_string().repeat(value.chars().count());
        format!("\x1b[1;97m{masked}\x1b[36m{}\x1b[0m", sym.cursor)
    } else {
        format!("\x1b[1;97m{value}\x1b[36m{}\x1b[0m", sym.cursor)
    };

    lines.push(format!("  \x1b[36m{}\x1b[0m  {input_display}", sym.bar));
    lines.push(format!("  \x1b[36m{}\x1b[0m", sym.bar_end));
    flush_frame_lines(stdout, &lines)
}

pub(super) fn render_clack_confirm_frame(
    stdout: &mut io::Stdout,
    message: &str,
    active_yes: bool,
) -> io::Result<usize> {
    let sym = prompt_symbols();
    let mut lines: Vec<String> = Vec::with_capacity(4);
    lines.push(format!(
        "  \x1b[36m{}\x1b[0m  \x1b[1;97m{message}\x1b[0m",
        sym.step_active
    ));

    let toggle = if active_yes {
        format!(
            "\x1b[32m{}\x1b[0m \x1b[1;97mYes\x1b[0m   \x1b[90m/   {} No\x1b[0m",
            sym.radio_active, sym.radio_inactive
        )
    } else {
        format!(
            "\x1b[90m{} Yes   /\x1b[0m   \x1b[32m{}\x1b[0m \x1b[1;97mNo\x1b[0m",
            sym.radio_inactive, sym.radio_active
        )
    };

    lines.push(format!("  \x1b[36m{}\x1b[0m  {toggle}", sym.bar));
    lines.push(format!("  \x1b[36m{}\x1b[0m", sym.bar_end));
    flush_frame_lines(stdout, &lines)
}

pub(super) fn compute_filtered_indices(options: &[ClackOption], filter: &str) -> Vec<usize> {
    let q = filter.trim().to_lowercase();
    if q.is_empty() {
        return (0..options.len()).collect();
    }
    let tokens: Vec<&str> = q.split_whitespace().collect();
    options
        .iter()
        .enumerate()
        .filter(|(_, opt)| tokens.iter().all(|t| opt.filter_text.contains(t)))
        .map(|(i, _)| i)
        .collect()
}

pub(super) fn clear_rendered_lines(stdout: &mut io::Stdout, lines: usize) -> io::Result<()> {
    if lines > 0 {
        execute!(
            stdout,
            cursor::MoveToColumn(0),
            cursor::MoveUp(lines as u16),
            Clear(ClearType::FromCursorDown)
        )?;
    }
    Ok(())
}

fn clamp_cursor_and_scroll(
    count: usize,
    max_rows: usize,
    cursor_pos: &mut usize,
    scroll_offset: &mut usize,
) {
    if count == 0 {
        *cursor_pos = 0;
        *scroll_offset = 0;
        return;
    }
    if *cursor_pos >= count {
        *cursor_pos = count - 1;
    }
    if *cursor_pos < *scroll_offset {
        *scroll_offset = *cursor_pos;
    } else if *cursor_pos >= *scroll_offset + max_rows {
        *scroll_offset = *cursor_pos + 1 - max_rows;
    }
}

fn compute_visible_label_pad(options: &[ClackOption], visible_slice: &[usize]) -> usize {
    visible_slice
        .iter()
        .map(|&idx| visible_width(&options[idx].label))
        .max()
        .unwrap_or(12)
        .clamp(12, 34)
}

fn format_option_hint_part(
    opt: &ClackOption,
    label_width: usize,
    label_pad: usize,
    max_line_width: usize,
    is_active: bool,
) -> String {
    let pad = " ".repeat(label_pad.saturating_sub(label_width) + 2);
    let used_cols = 8 + label_width + pad.len();
    let avail_hint = max_line_width.saturating_sub(used_cols);
    let hint_str = truncate_plain(&opt.hint, avail_hint);
    if hint_str.is_empty() {
        return String::new();
    }
    if is_active {
        format!("{pad}\x1b[36m{hint_str}\x1b[0m")
    } else {
        format!("{pad}\x1b[90m{hint_str}\x1b[0m")
    }
}

pub(super) fn render_clack_select_frame(
    stdout: &mut io::Stdout,
    message: &str,
    options: &[ClackOption],
    filter: &str,
    cursor_pos: &mut usize,
    scroll_offset: &mut usize,
    max_rows: usize,
) -> io::Result<usize> {
    let term_cols = terminal::size().map(|(c, _)| c as usize).unwrap_or(100);
    let max_line_width = term_cols.saturating_sub(4).max(40);

    let filtered = compute_filtered_indices(options, filter);
    let count = filtered.len();
    clamp_cursor_and_scroll(count, max_rows, cursor_pos, scroll_offset);

    let sym = prompt_symbols();
    let mut lines: Vec<String> = Vec::new();
    lines.push(format!(
        "  \x1b[36m{}\x1b[0m  \x1b[1;97m{message}\x1b[0m",
        sym.step_active
    ));

    if !filter.is_empty() {
        lines.push(format!(
            "  \x1b[36m{}\x1b[0m  \x1b[36mFilter:\x1b[0m \x1b[1;97m{filter}\x1b[36m{}\x1b[0m \x1b[90m({count}/{} matched)\x1b[0m",
            sym.bar,
            sym.cursor,
            options.len()
        ));
    } else if options.len() > max_rows {
        lines.push(format!(
            "  \x1b[36m{}\x1b[0m  \x1b[90mType to search/filter... ({}/{})\x1b[0m",
            sym.bar,
            if count > 0 { *cursor_pos + 1 } else { 0 },
            count
        ));
    }

    if count == 0 {
        lines.push(format!(
            "  \x1b[36m{}\x1b[0m  \x1b[33mNo matches for '{filter}' (press Backspace)\x1b[0m",
            sym.bar
        ));
    } else {
        let end = (*scroll_offset + max_rows).min(count);
        let visible_slice = &filtered[*scroll_offset..end];
        let label_pad = compute_visible_label_pad(options, visible_slice);

        for (rel_i, &orig_idx) in visible_slice.iter().enumerate() {
            let abs_i = *scroll_offset + rel_i;
            let is_active = abs_i == *cursor_pos;
            let opt = &options[orig_idx];
            let lw = visible_width(&opt.label);
            let hint_part = format_option_hint_part(opt, lw, label_pad, max_line_width, is_active);

            if is_active {
                lines.push(format!(
                    "  \x1b[36m{}\x1b[0m  \x1b[32m{}\x1b[0m \x1b[1;97m{}\x1b[0m{hint_part}",
                    sym.bar, sym.radio_active, opt.label
                ));
            } else {
                lines.push(format!(
                    "  \x1b[36m{}\x1b[0m  \x1b[90m{} {}\x1b[0m{hint_part}",
                    sym.bar, sym.radio_inactive, opt.label
                ));
            }
        }
    }

    let scroll_badge = if count > max_rows {
        format!(" {} {}/{}", sym.bullet, *cursor_pos + 1, count)
    } else {
        String::new()
    };
    lines.push(format!(
        "  \x1b[36m{}\x1b[0m  \x1b[90m{} move {} type to filter {} Enter select {} Esc cancel{scroll_badge}\x1b[0m",
        sym.bar, sym.arrows, sym.bullet, sym.bullet, sym.bullet
    ));
    lines.push(format!("  \x1b[36m{}\x1b[0m", sym.bar_end));
    flush_frame_lines(stdout, &lines)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_clack_multiselect_frame(
    stdout: &mut io::Stdout,
    message: &str,
    options: &[ClackOption],
    checked: &[bool],
    filter: &str,
    cursor_pos: &mut usize,
    scroll_offset: &mut usize,
    max_rows: usize,
) -> io::Result<usize> {
    let term_cols = terminal::size().map(|(c, _)| c as usize).unwrap_or(100);
    let max_line_width = term_cols.saturating_sub(4).max(40);

    let filtered = compute_filtered_indices(options, filter);
    let count = filtered.len();
    let total_checked = checked.iter().filter(|&&c| c).count();
    clamp_cursor_and_scroll(count, max_rows, cursor_pos, scroll_offset);

    let sym = prompt_symbols();
    let mut lines: Vec<String> = Vec::new();
    lines.push(format!(
        "  \x1b[36m{}\x1b[0m  \x1b[1;97m{message}\x1b[0m \x1b[90m({total_checked} checked)\x1b[0m",
        sym.step_active
    ));

    if !filter.is_empty() {
        lines.push(format!(
            "  \x1b[36m{}\x1b[0m  \x1b[36mFilter:\x1b[0m \x1b[1;97m{filter}\x1b[36m{}\x1b[0m \x1b[90m({count}/{} matched)\x1b[0m",
            sym.bar,
            sym.cursor,
            options.len()
        ));
    }

    if count == 0 {
        lines.push(format!(
            "  \x1b[36m{}\x1b[0m  \x1b[33mNo matches for '{filter}' (press Backspace)\x1b[0m",
            sym.bar
        ));
    } else {
        let end = (*scroll_offset + max_rows).min(count);
        let visible_slice = &filtered[*scroll_offset..end];
        let label_pad = compute_visible_label_pad(options, visible_slice);

        for (rel_i, &orig_idx) in visible_slice.iter().enumerate() {
            let abs_i = *scroll_offset + rel_i;
            let is_active = abs_i == *cursor_pos;
            let is_checked = checked[orig_idx];
            let opt = &options[orig_idx];
            let lw = visible_width(&opt.label);
            let hint_part = format_option_hint_part(opt, lw, label_pad, max_line_width, is_active);

            let box_icon = if is_checked {
                format!("\x1b[32m{}\x1b[0m", sym.check_active)
            } else if is_active {
                format!("\x1b[36m{}\x1b[0m", sym.check_inactive)
            } else {
                format!("\x1b[90m{}\x1b[0m", sym.check_inactive)
            };

            if is_active {
                lines.push(format!(
                    "  \x1b[36m{}\x1b[0m  {box_icon} \x1b[1;97m{}\x1b[0m{hint_part}",
                    sym.bar, opt.label
                ));
            } else {
                let label_style = if is_checked { "\x1b[97m" } else { "\x1b[90m" };
                lines.push(format!(
                    "  \x1b[36m{}\x1b[0m  {box_icon} {label_style}{}\x1b[0m{hint_part}",
                    sym.bar, opt.label
                ));
            }
        }
    }

    lines.push(format!(
        "  \x1b[36m{}\x1b[0m  \x1b[90m{} move {} Space toggle {} Ctrl+A all {} Enter confirm {} Esc cancel\x1b[0m",
        sym.bar, sym.arrows, sym.bullet, sym.bullet, sym.bullet, sym.bullet
    ));
    lines.push(format!("  \x1b[36m{}\x1b[0m", sym.bar_end));
    flush_frame_lines(stdout, &lines)
}

fn truncate_plain(s: &str, max_chars: usize) -> String {
    if max_chars < 4 {
        return String::new();
    }
    let char_count = s.chars().count();
    if char_count <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

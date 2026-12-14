mod render;
pub mod style;

pub use style::*;

use crossterm::{
    cursor,
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute, terminal,
};
use render::{
    clear_rendered_lines, compute_filtered_indices, render_clack_confirm_frame,
    render_clack_multiselect_frame, render_clack_select_frame, render_clack_text_frame,
};
use std::io;

fn restore_terminal(stdout: &mut io::Stdout, rendered_lines: usize) -> io::Result<()> {
    clear_rendered_lines(stdout, rendered_lines)?;
    let _ = execute!(stdout, cursor::Show);
    terminal::disable_raw_mode()?;
    platform_impl::ensure_normal_console_mode();
    Ok(())
}

fn print_step_cancelled(message: &str) {
    println!("  \x1b[31m{S_STEP_CANCEL}\x1b[0m  \x1b[1m{message}\x1b[0m");
    println!("  \x1b[90m{S_BAR}\x1b[0m  \x1b[90;3mCancelled\x1b[0m");
    println!("  \x1b[90m{S_BAR}\x1b[0m");
}

/// Interactive `@clack/prompts` single-select with live type-to-filter, viewport scrolling, and step collapse.
/// In Non-TTY (Agent mode), fails fast with available options instead of hanging on stdin.
pub fn clack_select(
    message: &str,
    options: &[ClackOption],
    default_idx: usize,
    max_visible: usize,
) -> io::Result<Option<usize>> {
    if options.is_empty() {
        return Ok(None);
    }

    // Non-TTY Zero-Hang Guard for AI Agents & CI pipelines
    if !is_interactive_tty() {
        let available: Vec<String> = options
            .iter()
            .take(15)
            .map(|o| strip_ansi_codes(&o.label))
            .collect();
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            format!(
                "Non-interactive terminal: cannot prompt '{}'. Pass target explicitly via CLI arguments. Available options: [{}]",
                strip_ansi_codes(message),
                available.join(", ")
            ),
        ));
    }

    let mut stdout = io::stdout();
    let mut filter = String::new();
    let mut cursor_pos = default_idx.min(options.len().saturating_sub(1));
    let mut scroll_offset = 0usize;
    let max_rows = max_visible.max(5);

    terminal::enable_raw_mode()?;
    let _ = execute!(stdout, cursor::Hide);

    let mut rendered_lines = render_clack_select_frame(
        &mut stdout,
        message,
        options,
        &filter,
        &mut cursor_pos,
        &mut scroll_offset,
        max_rows,
    )?;

    let result: io::Result<Option<usize>> = loop {
        let ev = event::read()?;
        if let Event::Key(key) = ev {
            if !matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
                continue;
            }

            let filtered_indices = compute_filtered_indices(options, &filter);
            let count = filtered_indices.len();

            match key.code {
                KeyCode::Esc => break Ok(None),
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    break Ok(None);
                }
                KeyCode::Enter => {
                    if let Some(&orig_idx) = filtered_indices.get(cursor_pos) {
                        break Ok(Some(orig_idx));
                    }
                }
                KeyCode::Up | KeyCode::BackTab => {
                    if count > 0 {
                        if cursor_pos == 0 {
                            cursor_pos = count - 1;
                        } else {
                            cursor_pos -= 1;
                        }
                    }
                }
                KeyCode::Down | KeyCode::Tab => {
                    if count > 0 {
                        cursor_pos = (cursor_pos + 1) % count;
                    }
                }
                KeyCode::PageUp => {
                    if count > 0 {
                        cursor_pos = cursor_pos.saturating_sub(max_rows);
                    }
                }
                KeyCode::PageDown => {
                    if count > 0 {
                        cursor_pos = (cursor_pos + max_rows).min(count - 1);
                    }
                }
                KeyCode::Home => {
                    cursor_pos = 0;
                }
                KeyCode::End => {
                    if count > 0 {
                        cursor_pos = count - 1;
                    }
                }
                KeyCode::Backspace => {
                    filter.pop();
                    cursor_pos = 0;
                    scroll_offset = 0;
                }
                KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    filter.clear();
                    cursor_pos = 0;
                    scroll_offset = 0;
                }
                KeyCode::Char(ch)
                    if !key.modifiers.contains(KeyModifiers::CONTROL)
                        && !key.modifiers.contains(KeyModifiers::ALT) =>
                {
                    filter.push(ch);
                    cursor_pos = 0;
                    scroll_offset = 0;
                }
                _ => continue,
            }

            clear_rendered_lines(&mut stdout, rendered_lines)?;
            rendered_lines = render_clack_select_frame(
                &mut stdout,
                message,
                options,
                &filter,
                &mut cursor_pos,
                &mut scroll_offset,
                max_rows,
            )?;
        }
    };

    restore_terminal(&mut stdout, rendered_lines)?;

    match result {
        Ok(Some(idx)) => {
            let chosen = &options[idx];
            println!("  \x1b[32m{S_STEP_SUBMIT}\x1b[0m  \x1b[1m{message}\x1b[0m");
            println!(
                "  \x1b[90m{S_BAR}\x1b[0m  \x1b[36m{}\x1b[0m",
                chosen.summary
            );
            println!("  \x1b[90m{S_BAR}\x1b[0m");
            Ok(Some(idx))
        }
        Ok(None) => {
            print_step_cancelled(message);
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// Interactive `@clack/prompts` multi-select with Spacebar toggle (`◼`/`◻`), Ctrl+A select-all, and live filter.
/// If user presses Enter without checking any box via Space, selects the currently focused item.
pub fn clack_multiselect(
    message: &str,
    options: &[ClackOption],
    initial_selected: &[usize],
    max_visible: usize,
) -> io::Result<Option<Vec<usize>>> {
    if options.is_empty() {
        return Ok(None);
    }

    if !is_interactive_tty() {
        let available: Vec<String> = options
            .iter()
            .take(15)
            .map(|o| strip_ansi_codes(&o.label))
            .collect();
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            format!(
                "Non-interactive terminal: cannot prompt '{}'. Available options: [{}]",
                strip_ansi_codes(message),
                available.join(", ")
            ),
        ));
    }

    let mut stdout = io::stdout();
    let mut filter = String::new();
    let mut cursor_pos = 0usize;
    let mut scroll_offset = 0usize;
    let max_rows = max_visible.max(5);
    let mut checked: Vec<bool> = vec![false; options.len()];
    for &idx in initial_selected {
        if idx < checked.len() {
            checked[idx] = true;
        }
    }

    terminal::enable_raw_mode()?;
    let _ = execute!(stdout, cursor::Hide);

    let mut rendered_lines = render_clack_multiselect_frame(
        &mut stdout,
        message,
        options,
        &checked,
        &filter,
        &mut cursor_pos,
        &mut scroll_offset,
        max_rows,
    )?;

    let result: io::Result<Option<Vec<usize>>> = loop {
        let ev = event::read()?;
        if let Event::Key(key) = ev {
            if !matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
                continue;
            }

            let filtered_indices = compute_filtered_indices(options, &filter);
            let count = filtered_indices.len();

            match key.code {
                KeyCode::Esc => break Ok(None),
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    break Ok(None);
                }
                KeyCode::Enter => {
                    let mut chosen: Vec<usize> = checked
                        .iter()
                        .enumerate()
                        .filter_map(|(i, &is_on)| if is_on { Some(i) } else { None })
                        .collect();
                    if chosen.is_empty() {
                        if let Some(&orig_idx) = filtered_indices.get(cursor_pos) {
                            chosen.push(orig_idx);
                        }
                    }
                    if !chosen.is_empty() {
                        break Ok(Some(chosen));
                    }
                }
                KeyCode::Char(' ') => {
                    if let Some(&orig_idx) = filtered_indices.get(cursor_pos) {
                        checked[orig_idx] = !checked[orig_idx];
                    }
                }
                KeyCode::Char('a') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    let all_filtered_checked = filtered_indices.iter().all(|&i| checked[i]);
                    for &i in &filtered_indices {
                        checked[i] = !all_filtered_checked;
                    }
                }
                KeyCode::Up | KeyCode::BackTab => {
                    if count > 0 {
                        if cursor_pos == 0 {
                            cursor_pos = count - 1;
                        } else {
                            cursor_pos -= 1;
                        }
                    }
                }
                KeyCode::Down | KeyCode::Tab => {
                    if count > 0 {
                        cursor_pos = (cursor_pos + 1) % count;
                    }
                }
                KeyCode::PageUp => {
                    if count > 0 {
                        cursor_pos = cursor_pos.saturating_sub(max_rows);
                    }
                }
                KeyCode::PageDown => {
                    if count > 0 {
                        cursor_pos = (cursor_pos + max_rows).min(count - 1);
                    }
                }
                KeyCode::Backspace => {
                    filter.pop();
                    cursor_pos = 0;
                    scroll_offset = 0;
                }
                KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    filter.clear();
                    cursor_pos = 0;
                    scroll_offset = 0;
                }
                KeyCode::Char(ch)
                    if !key.modifiers.contains(KeyModifiers::CONTROL)
                        && !key.modifiers.contains(KeyModifiers::ALT) =>
                {
                    filter.push(ch);
                    cursor_pos = 0;
                    scroll_offset = 0;
                }
                _ => continue,
            }

            clear_rendered_lines(&mut stdout, rendered_lines)?;
            rendered_lines = render_clack_multiselect_frame(
                &mut stdout,
                message,
                options,
                &checked,
                &filter,
                &mut cursor_pos,
                &mut scroll_offset,
                max_rows,
            )?;
        }
    };

    restore_terminal(&mut stdout, rendered_lines)?;

    match result {
        Ok(Some(indices)) => {
            let summaries: Vec<&str> = indices
                .iter()
                .map(|&i| options[i].summary.as_str())
                .collect();
            println!("  \x1b[32m{S_STEP_SUBMIT}\x1b[0m  \x1b[1m{message}\x1b[0m");
            println!(
                "  \x1b[90m{S_BAR}\x1b[0m  \x1b[36m{}\x1b[0m \x1b[90m({} selected)\x1b[0m",
                summaries.join(", "),
                indices.len()
            );
            println!("  \x1b[90m{S_BAR}\x1b[0m");
            Ok(Some(indices))
        }
        Ok(None) => {
            print_step_cancelled(message);
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

fn run_raw_line_input(
    message: &str,
    hint_placeholder: &str,
    default_val: Option<&str>,
    is_password: bool,
) -> io::Result<Option<String>> {
    let mut stdout = io::stdout();
    let mut value = String::new();

    terminal::enable_raw_mode()?;
    let _ = execute!(stdout, cursor::Hide);

    let mut rendered_lines =
        render_clack_text_frame(&mut stdout, message, &value, hint_placeholder, is_password)?;

    let result: io::Result<Option<String>> = loop {
        let ev = event::read()?;
        if let Event::Key(key) = ev {
            if !matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
                continue;
            }
            match key.code {
                KeyCode::Esc => break Ok(None),
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    break Ok(None);
                }
                KeyCode::Enter => {
                    let trimmed = value.trim().to_string();
                    if trimmed.is_empty()
                        && let Some(def) = default_val
                    {
                        break Ok(Some(def.to_string()));
                    }
                    break Ok(Some(trimmed));
                }
                KeyCode::Backspace => {
                    value.pop();
                }
                KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    value.clear();
                }
                KeyCode::Char(ch)
                    if !key.modifiers.contains(KeyModifiers::CONTROL)
                        && !key.modifiers.contains(KeyModifiers::ALT) =>
                {
                    value.push(ch);
                }
                _ => continue,
            }

            clear_rendered_lines(&mut stdout, rendered_lines)?;
            rendered_lines = render_clack_text_frame(
                &mut stdout,
                message,
                &value,
                hint_placeholder,
                is_password,
            )?;
        }
    };

    restore_terminal(&mut stdout, rendered_lines)?;
    result
}

/// Interactive `@clack/prompts` text input along the vertical rail (`│`)
pub fn clack_text(
    message: &str,
    placeholder: Option<&str>,
    default_val: Option<&str>,
) -> io::Result<Option<String>> {
    if !is_interactive_tty() {
        if let Some(def) = default_val {
            return Ok(Some(def.to_string()));
        }
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            format!(
                "Non-interactive terminal: missing required input for '{}'. Pass value via CLI flag.",
                strip_ansi_codes(message)
            ),
        ));
    }

    let hint_placeholder = placeholder.or(default_val).unwrap_or("");
    match run_raw_line_input(message, hint_placeholder, default_val, false) {
        Ok(Some(val)) => {
            let display_val = if val.is_empty() {
                "(empty)"
            } else {
                val.as_str()
            };
            println!("  \x1b[32m{S_STEP_SUBMIT}\x1b[0m  \x1b[1m{message}\x1b[0m");
            println!("  \x1b[90m{S_BAR}\x1b[0m  \x1b[36m{display_val}\x1b[0m");
            println!("  \x1b[90m{S_BAR}\x1b[0m");
            Ok(Some(val))
        }
        Ok(None) => {
            print_step_cancelled(message);
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// Interactive `@clack/prompts` password input masked with `▪` along the vertical rail (`│`)
pub fn clack_password(message: &str) -> io::Result<Option<String>> {
    if !is_interactive_tty() {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            format!(
                "Non-interactive terminal: missing required secret input for '{}'. Pass via CLI flag or env.",
                strip_ansi_codes(message)
            ),
        ));
    }

    match run_raw_line_input(message, "", None, true) {
        Ok(Some(val)) => {
            let masked = S_PASSWORD_MASK
                .to_string()
                .repeat(val.chars().count().clamp(6, 12));
            println!("  \x1b[32m{S_STEP_SUBMIT}\x1b[0m  \x1b[1m{message}\x1b[0m");
            println!("  \x1b[90m{S_BAR}\x1b[0m  \x1b[90m{masked}\x1b[0m");
            println!("  \x1b[90m{S_BAR}\x1b[0m");
            Ok(Some(val))
        }
        Ok(None) => {
            print_step_cancelled(message);
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// Interactive `@clack/prompts` Yes/No confirmation prompt (`● Yes / ○ No`)
pub fn clack_confirm(message: &str, default_yes: bool) -> io::Result<Option<bool>> {
    if !is_interactive_tty() {
        return Ok(Some(default_yes));
    }

    let mut stdout = io::stdout();
    let mut active_yes = default_yes;

    terminal::enable_raw_mode()?;
    let _ = execute!(stdout, cursor::Hide);

    let mut rendered_lines = render_clack_confirm_frame(&mut stdout, message, active_yes)?;

    let result: io::Result<Option<bool>> = loop {
        let ev = event::read()?;
        if let Event::Key(key) = ev {
            if !matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
                continue;
            }
            match key.code {
                KeyCode::Esc => break Ok(None),
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    break Ok(None);
                }
                KeyCode::Enter => break Ok(Some(active_yes)),
                KeyCode::Left
                | KeyCode::Right
                | KeyCode::Up
                | KeyCode::Down
                | KeyCode::Tab
                | KeyCode::BackTab => {
                    active_yes = !active_yes;
                }
                KeyCode::Char('y') | KeyCode::Char('Y') => {
                    break Ok(Some(true));
                }
                KeyCode::Char('n') | KeyCode::Char('N') => {
                    break Ok(Some(false));
                }
                _ => continue,
            }

            clear_rendered_lines(&mut stdout, rendered_lines)?;
            rendered_lines = render_clack_confirm_frame(&mut stdout, message, active_yes)?;
        }
    };

    restore_terminal(&mut stdout, rendered_lines)?;

    match result {
        Ok(Some(yes)) => {
            let label = if yes { "Yes" } else { "No" };
            println!("  \x1b[32m{S_STEP_SUBMIT}\x1b[0m  \x1b[1m{message}\x1b[0m");
            println!("  \x1b[90m{S_BAR}\x1b[0m  \x1b[36m{label}\x1b[0m");
            println!("  \x1b[90m{S_BAR}\x1b[0m");
            Ok(Some(yes))
        }
        Ok(None) => {
            print_step_cancelled(message);
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// Prompt user for standard text input (delegates to `@clack/prompts` `clack_text` on TTY)
pub fn prompt_input(label: &str, default: Option<&str>) -> io::Result<String> {
    match clack_text(label, default, default)? {
        Some(val) => Ok(val),
        None => Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Input cancelled by user",
        )),
    }
}

/// Prompt user for password input (delegates to `@clack/prompts` `clack_password` on TTY)
pub fn prompt_password(label: &str) -> io::Result<String> {
    match clack_password(label)? {
        Some(val) => Ok(val),
        None => Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Password input cancelled by user",
        )),
    }
}

/// Display an interactive choice list (`@clack/prompts` style on TTY, zero-hang error on Non-TTY)
pub fn prompt_select(label: &str, options: &[&str], default_idx: usize) -> io::Result<usize> {
    let clack_opts: Vec<ClackOption> = options
        .iter()
        .map(|&o| ClackOption::new(o, "", o))
        .collect();
    match clack_select(label, &clack_opts, default_idx, 10)? {
        Some(idx) => Ok(idx),
        None => Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Selection cancelled by user",
        )),
    }
}

#[cfg(windows)]
#[allow(clippy::upper_case_acronyms)]
mod platform_impl {
    type HANDLE = *mut std::ffi::c_void;
    type BOOL = i32;
    type DWORD = u32;

    const STD_INPUT_HANDLE: DWORD = 0xFFFFFFF6; // ((DWORD)-10)
    const ENABLE_PROCESSED_INPUT: DWORD = 0x0001;
    const ENABLE_LINE_INPUT: DWORD = 0x0002;
    const ENABLE_ECHO_INPUT: DWORD = 0x0004;

    unsafe extern "system" {
        fn GetStdHandle(nStdHandle: DWORD) -> HANDLE;
        fn GetConsoleMode(hConsoleHandle: HANDLE, lpMode: *mut DWORD) -> BOOL;
        fn SetConsoleMode(hConsoleHandle: HANDLE, dwMode: DWORD) -> BOOL;
    }

    pub fn ensure_normal_console_mode() {
        unsafe {
            let handle = GetStdHandle(STD_INPUT_HANDLE);
            if !handle.is_null() && handle as isize != -1 {
                let mut mode: DWORD = 0;
                if GetConsoleMode(handle, &mut mode) != 0 {
                    SetConsoleMode(
                        handle,
                        mode | ENABLE_PROCESSED_INPUT | ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT,
                    );
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod platform_impl {
    pub fn ensure_normal_console_mode() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_strip_ansi_codes() {
        let input = "\x1b[32m● RUNNING\x1b[0m \x1b[1;97mmy-vps\x1b[0m";
        assert_eq!(strip_ansi_codes(input), "● RUNNING my-vps");
    }

    #[test]
    fn test_compute_filtered_indices() {
        let opts = vec![
            ClackOption::new("my-vps", "1080", "my-vps"),
            ClackOption::new("my-pc", "disabled", "my-pc"),
        ];
        assert_eq!(compute_filtered_indices(&opts, "vps"), vec![0]);
        assert_eq!(compute_filtered_indices(&opts, "1080"), vec![0]);
        assert_eq!(compute_filtered_indices(&opts, ""), vec![0, 1]);
    }
}

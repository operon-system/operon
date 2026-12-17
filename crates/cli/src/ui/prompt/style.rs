use super::super::colors::{self, visible_width};
use crossterm::{cursor, execute};
use std::io::{self, IsTerminal, Write};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

// @clack/prompts Unicode Box-Drawing & State Symbols
pub const S_BAR_START: &str = "┌";
pub const S_BAR: &str = "│";
pub const S_BAR_END: &str = "└";
pub const S_STEP_ACTIVE: &str = "◆";
pub const S_STEP_SUBMIT: &str = "◇";
pub const S_STEP_WARN: &str = "▲";
pub const S_STEP_CANCEL: &str = "■";
pub const S_STEP_SKIP: &str = "○";
pub const S_RADIO_ACTIVE: &str = "●";
pub const S_RADIO_INACTIVE: &str = "○";
pub const S_CHECK_ACTIVE: &str = "◼";
pub const S_CHECK_INACTIVE: &str = "◻";
pub const S_PASSWORD_MASK: char = '▪';

#[derive(Debug, Clone, Copy)]
pub struct PromptSymbols {
    pub bar_start: &'static str,
    pub bar: &'static str,
    pub bar_end: &'static str,
    pub tee_left: &'static str,
    pub corner_tr: &'static str,
    pub corner_br: &'static str,
    pub horiz: &'static str,
    pub step_active: &'static str,
    pub step_submit: &'static str,
    pub step_warn: &'static str,
    pub step_cancel: &'static str,
    pub step_skip: &'static str,
    pub radio_active: &'static str,
    pub radio_inactive: &'static str,
    pub check_active: &'static str,
    pub check_inactive: &'static str,
    pub password_mask: char,
    pub cursor: &'static str,
    pub bar_filled: &'static str,
    pub bar_empty: &'static str,
    pub bullet: &'static str,
    pub arrows: &'static str,
    pub spinner_frames: &'static [&'static str],
}

pub const UNICODE_SYMBOLS: PromptSymbols = PromptSymbols {
    bar_start: S_BAR_START,
    bar: S_BAR,
    bar_end: S_BAR_END,
    tee_left: "├",
    corner_tr: "╮",
    corner_br: "╯",
    horiz: "─",
    step_active: S_STEP_ACTIVE,
    step_submit: S_STEP_SUBMIT,
    step_warn: S_STEP_WARN,
    step_cancel: S_STEP_CANCEL,
    step_skip: S_STEP_SKIP,
    radio_active: S_RADIO_ACTIVE,
    radio_inactive: S_RADIO_INACTIVE,
    check_active: S_CHECK_ACTIVE,
    check_inactive: S_CHECK_INACTIVE,
    password_mask: S_PASSWORD_MASK,
    cursor: "▏",
    bar_filled: "█",
    bar_empty: "░",
    bullet: "•",
    arrows: "↑/↓",
    spinner_frames: &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"],
};

pub const ASCII_SYMBOLS: PromptSymbols = PromptSymbols {
    bar_start: "+",
    bar: "|",
    bar_end: "+",
    tee_left: "+",
    corner_tr: "+",
    corner_br: "+",
    horiz: "-",
    step_active: "*",
    step_submit: "o",
    step_warn: "!",
    step_cancel: "x",
    step_skip: "-",
    radio_active: ">",
    radio_inactive: " ",
    check_active: "[x]",
    check_inactive: "[ ]",
    password_mask: '*',
    cursor: "_",
    bar_filled: "#",
    bar_empty: "-",
    bullet: "|",
    arrows: "Up/Down",
    spinner_frames: &["-", "\\", "|", "/"],
};

/// Returns false on legacy Windows `conhost.exe` (PowerShell 5.1 / cmd without Windows Terminal),
/// whose default fonts (`Consolas` / `Lucida Console`) lack Braille and geometric Unicode glyphs.
pub fn supports_unicode_symbols() -> bool {
    if let Ok(flag) = std::env::var("OPERON_CLI_ASCII") {
        let f = flag.trim();
        if f == "1" || f.eq_ignore_ascii_case("true") {
            return false;
        }
        if f == "0" || f.eq_ignore_ascii_case("false") {
            return true;
        }
    }
    #[cfg(windows)]
    {
        std::env::var_os("WT_SESSION").is_some()
            || std::env::var_os("ConEmuPID").is_some()
            || std::env::var_os("TERM_PROGRAM").is_some()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

pub fn prompt_symbols() -> &'static PromptSymbols {
    if supports_unicode_symbols() {
        &UNICODE_SYMBOLS
    } else {
        &ASCII_SYMBOLS
    }
}

/// Check if interactive TTY mode is active for human user
#[inline]
pub fn is_interactive_tty() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal()
}

/// Strip ANSI escape codes for compact Non-TTY / AI Agent output
pub fn strip_ansi_codes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for ch in chars.by_ref() {
                    if ch.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Option item for `@clack/prompts`-style interactive selector
#[derive(Debug, Clone)]
pub struct ClackOption {
    /// Primary label shown next to radio circle or checkbox
    pub label: String,
    /// Secondary muted hint shown beside the active/inactive option
    pub hint: String,
    /// Compact summary shown after selection is confirmed (`◇`)
    pub summary: String,
    /// Searchable text used when live-filtering by typing
    pub filter_text: String,
}

impl ClackOption {
    pub fn new(
        label: impl Into<String>,
        hint: impl Into<String>,
        summary: impl Into<String>,
    ) -> Self {
        let l = label.into();
        let h = hint.into();
        let s = summary.into();
        let filter_text = format!(
            "{} {} {}",
            strip_ansi_codes(&l),
            strip_ansi_codes(&h),
            strip_ansi_codes(&s)
        )
        .to_lowercase();
        Self {
            label: l,
            hint: h,
            summary: s,
            filter_text,
        }
    }
}

/// Render `@clack/prompts` intro header (`┌  badge  subtitle`)
/// In Non-TTY (Agent mode), prints a single token-compact line without box clutter.
pub fn clack_intro(badge: &str, subtitle: &str) {
    if io::stdout().is_terminal() {
        let sym = prompt_symbols();
        println!();
        println!(
            "  \x1b[90m{}\x1b[0m  \x1b[46;30;1m {badge} \x1b[0m \x1b[90m{subtitle}\x1b[0m",
            sym.bar_start
        );
        println!("  \x1b[90m{}\x1b[0m", sym.bar);
    } else {
        println!(
            "[{}] {}",
            strip_ansi_codes(badge),
            strip_ansi_codes(subtitle)
        );
    }
}

/// Render `@clack/prompts` outro footer (`└  message`)
pub fn clack_outro(message: &str) {
    if io::stdout().is_terminal() {
        let sym = prompt_symbols();
        println!("  \x1b[90m{}\x1b[0m  {message}", sym.bar_end);
        println!();
    } else {
        println!("[DONE] {}", strip_ansi_codes(message));
    }
}

/// Render `@clack/prompts` cancel footer (`└  message`)
pub fn clack_cancel(message: &str) {
    if io::stdout().is_terminal() {
        let sym = prompt_symbols();
        println!("  \x1b[90m{}\x1b[0m  \x1b[31m{message}\x1b[0m", sym.bar_end);
        println!();
    } else {
        eprintln!("[CANCELLED] {}", strip_ansi_codes(message));
    }
}

/// Render a completed step along the Clack rail (`◇  message`)
pub fn clack_step_ok(message: impl std::fmt::Display) {
    let msg = message.to_string();
    if io::stdout().is_terminal() {
        let sym = prompt_symbols();
        println!("  \x1b[32m{}\x1b[0m  {msg}", sym.step_submit);
        println!("  \x1b[90m{}\x1b[0m", sym.bar);
    } else {
        println!("[OK] {}", strip_ansi_codes(&msg));
    }
}

/// Render an informational step along the Clack rail (`◆  message`)
pub fn clack_step_info(message: impl std::fmt::Display) {
    let msg = message.to_string();
    if io::stdout().is_terminal() {
        let sym = prompt_symbols();
        println!("  \x1b[36m{}\x1b[0m  {msg}", sym.step_active);
        println!("  \x1b[90m{}\x1b[0m", sym.bar);
    } else {
        println!("[INFO] {}", strip_ansi_codes(&msg));
    }
}

/// Render a warning step along the Clack rail (`▲  message`)
pub fn clack_step_warn(message: impl std::fmt::Display) {
    let msg = message.to_string();
    if io::stderr().is_terminal() {
        let sym = prompt_symbols();
        eprintln!("  \x1b[33m{}\x1b[0m  \x1b[33m{msg}\x1b[0m", sym.step_warn);
        eprintln!("  \x1b[90m{}\x1b[0m", sym.bar);
    } else {
        eprintln!("[WARN] {}", strip_ansi_codes(&msg));
    }
}

/// Render an error step along the Clack rail (`■  message`)
pub fn clack_step_err(message: impl std::fmt::Display) {
    let msg = message.to_string();
    if io::stderr().is_terminal() {
        let sym = prompt_symbols();
        eprintln!("  \x1b[31m{}\x1b[0m  \x1b[31m{msg}\x1b[0m", sym.step_cancel);
        eprintln!("  \x1b[90m{}\x1b[0m", sym.bar);
    } else {
        eprintln!("[ERROR] {}", strip_ansi_codes(&msg));
    }
}

/// Render a skipped step along the Clack rail (`○  message`)
pub fn clack_step_skip(message: impl std::fmt::Display) {
    let msg = message.to_string();
    if io::stdout().is_terminal() {
        let sym = prompt_symbols();
        println!("  \x1b[90m{}  {msg}\x1b[0m", sym.step_skip);
        println!("  \x1b[90m{}\x1b[0m", sym.bar);
    } else {
        println!("[SKIP] {}", strip_ansi_codes(&msg));
    }
}

/// Render a boxed `@clack/prompts` note attached to the vertical rail
pub fn clack_note(title: &str, lines: &[impl AsRef<str>]) {
    if !io::stdout().is_terminal() {
        let joined: Vec<String> = lines
            .iter()
            .map(|l| strip_ansi_codes(l.as_ref()).trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        println!("[{}] {}", strip_ansi_codes(title), joined.join(" | "));
        return;
    }

    let title_w = visible_width(title);
    let max_line_w = lines
        .iter()
        .map(|l| visible_width(l.as_ref()))
        .max()
        .unwrap_or(0);
    let inner_w = title_w.max(max_line_w).max(28) + 4;

    let sym = prompt_symbols();
    let top_dashes = inner_w.saturating_sub(title_w + 3);
    println!(
        "  \x1b[36m{}\x1b[0m  \x1b[1;97m{title}\x1b[0m \x1b[90m{}{}\x1b[0m",
        sym.step_submit,
        sym.horiz.repeat(top_dashes),
        sym.corner_tr
    );
    for line in lines {
        let s = line.as_ref();
        let lw = visible_width(s);
        let pad = " ".repeat(inner_w.saturating_sub(lw + 2));
        println!(
            "  \x1b[90m{}\x1b[0m  {s}{pad}\x1b[90m{}\x1b[0m",
            sym.bar, sym.bar
        );
    }
    println!(
        "  \x1b[90m{}{}{}\x1b[0m",
        sym.tee_left,
        sym.horiz.repeat(inner_w + 1),
        sym.corner_br
    );
    println!("  \x1b[90m{}\x1b[0m", sym.bar);
}

/// Render a multi-line block (such as a Table or Card) indented along the Clack rail (`│`)
pub fn clack_block(rendered: &str) {
    if !io::stdout().is_terminal() {
        for line in rendered.lines() {
            let clean = strip_ansi_codes(line);
            let trimmed = clean.trim();
            if !trimmed.is_empty()
                && !trimmed.starts_with('╭')
                && !trimmed.starts_with('├')
                && !trimmed.starts_with('╰')
            {
                println!("{}", trimmed);
            }
        }
        return;
    }

    let sym = prompt_symbols();
    for line in rendered.lines() {
        println!("  \x1b[90m{}\x1b[0m  {}", sym.bar, line.trim_start());
    }
    println!("  \x1b[90m{}\x1b[0m", sym.bar);
}

/// RAII `@clack/prompts` animated spinner (`⠋ ⠙ ⠹ ⠸ ⠼ ⠴ ⠦ ⠧ ⠇ ⠏`)
/// Automatically cleans up terminal line on completion, failure, or drop.
/// In Non-TTY (Agent mode), emits zero animation frames to save tokens.
pub struct ClackSpinner {
    active: Arc<AtomicBool>,
    message: Arc<std::sync::Mutex<String>>,
    handle: Option<std::thread::JoinHandle<()>>,
    start_time: Instant,
    is_tty: bool,
}

impl ClackSpinner {
    pub fn start(message: impl Into<String>) -> Self {
        let msg = Arc::new(std::sync::Mutex::new(message.into()));
        let is_tty = io::stderr().is_terminal() && io::stdout().is_terminal();
        let active = Arc::new(AtomicBool::new(true));
        let start_time = Instant::now();

        let handle = if is_tty {
            let active_clone = Arc::clone(&active);
            let msg_clone = Arc::clone(&msg);
            Some(std::thread::spawn(move || {
                let frames = prompt_symbols().spinner_frames;
                let mut idx = 0usize;
                let _ = execute!(io::stderr(), cursor::Hide);
                while active_clone.load(Ordering::Relaxed) {
                    let frame = frames[idx % frames.len()];
                    let text = msg_clone.lock().map(|g| g.clone()).unwrap_or_default();
                    eprint!("\r\x1b[2K  \x1b[36m{frame}\x1b[0m  \x1b[90m{text}\x1b[0m");
                    let _ = io::stderr().flush();
                    idx = idx.wrapping_add(1);
                    std::thread::sleep(Duration::from_millis(70));
                }
            }))
        } else {
            None
        };

        Self {
            active,
            message: msg,
            handle,
            start_time,
            is_tty,
        }
    }

    /// Update the live message shown next to the animated spinner.
    pub fn set_message(&self, message: impl Into<String>) {
        if let Ok(mut guard) = self.message.lock() {
            *guard = message.into();
        }
    }

    fn stop_thread(&mut self) {
        if self.active.swap(false, Ordering::SeqCst) {
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
            if self.is_tty {
                eprint!("\r\x1b[2K");
                let _ = io::stderr().flush();
                let _ = execute!(io::stderr(), cursor::Show);
            }
        }
    }

    /// Stop spinner and erase line silently (e.g. before opening an interactive selector)
    pub fn clear(mut self) {
        self.stop_thread();
    }

    /// Complete spinner with a `◇` success step along the Clack rail
    pub fn finish(mut self, message: impl std::fmt::Display) {
        let elapsed = self.start_time.elapsed();
        self.stop_thread();
        let time_badge = if elapsed.as_millis() >= 100 {
            format!(
                " {MUTED}({:.1}s){RESET}",
                elapsed.as_secs_f64(),
                MUTED = colors::MUTED,
                RESET = colors::RESET
            )
        } else {
            String::new()
        };
        clack_step_ok(format!("{}{}", message, time_badge));
    }

    /// Complete spinner with a `■` error step along the Clack rail
    pub fn fail(mut self, message: impl std::fmt::Display) {
        self.stop_thread();
        clack_step_err(message);
    }
}

impl Drop for ClackSpinner {
    fn drop(&mut self) {
        self.stop_thread();
    }
}

/// Formats a compact download progress bar with percentage and megabyte counters.
pub fn format_download_bar(label: &str, downloaded: u64, total: Option<u64>) -> String {
    let dl_mb = downloaded as f64 / 1_048_576.0;
    if let Some(tot) = total
        && tot > 0
    {
        let ratio = (downloaded as f64 / tot as f64).clamp(0.0, 1.0);
        let pct = ratio * 100.0;
        let width = 18usize;
        let filled = (ratio * width as f64).round() as usize;
        let sym = prompt_symbols();
        let bar_filled = sym.bar_filled.repeat(filled.min(width));
        let bar_empty = sym.bar_empty.repeat(width.saturating_sub(filled));
        let tot_mb = tot as f64 / 1_048_576.0;
        format!(
            "{label}  \x1b[36m{bar_filled}\x1b[90m{bar_empty}\x1b[0m  \x1b[1m{pct:5.1}%\x1b[0m \x1b[90m({dl_mb:.1}/{tot_mb:.1} MB)\x1b[0m"
        )
    } else {
        format!("{label}  \x1b[90m({dl_mb:.1} MB)\x1b[0m")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_symbols_contain_only_ascii() {
        for s in [
            ASCII_SYMBOLS.bar_start,
            ASCII_SYMBOLS.bar,
            ASCII_SYMBOLS.bar_end,
            ASCII_SYMBOLS.step_active,
            ASCII_SYMBOLS.step_submit,
            ASCII_SYMBOLS.step_warn,
            ASCII_SYMBOLS.step_cancel,
            ASCII_SYMBOLS.radio_active,
            ASCII_SYMBOLS.check_active,
            ASCII_SYMBOLS.bar_filled,
            ASCII_SYMBOLS.bar_empty,
        ] {
            assert!(s.is_ascii(), "expected ASCII symbol, got {s}");
        }
        assert!(ASCII_SYMBOLS.spinner_frames.iter().all(|f| f.is_ascii()));
    }
}

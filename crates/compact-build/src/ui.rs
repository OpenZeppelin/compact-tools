//! The two output streams and their message forms.

use std::io::{IsTerminal, Stderr, Stdout, Write};

use anstyle::{AnsiColor, Style};

use crate::env::Env;

/// The colour of a line's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Blue,
    Green,
    Red,
    Yellow,
    Cyan,
    Gray,
}

impl Tone {
    fn style(self) -> Option<Style> {
        let color = match self {
            Self::Plain => return None,
            Self::Blue => AnsiColor::Blue,
            Self::Green => AnsiColor::Green,
            Self::Red => AnsiColor::Red,
            Self::Yellow => AnsiColor::Yellow,
            Self::Cyan => AnsiColor::Cyan,
            Self::Gray => AnsiColor::BrightBlack,
        };
        Some(Style::new().fg_color(Some(color.into())))
    }
}

/// Spinner lines to stderr, blocks and prints to stdout; colour only on a terminal without
/// `NO_COLOR`. A spinner never animates: `start` prints `- <text>` and its outcome prints
/// a second line.
pub struct Ui<'a> {
    out: &'a mut dyn Write,
    err: &'a mut dyn Write,
    out_color: bool,
    err_color: bool,
}

impl<'a> Ui<'a> {
    #[must_use]
    pub fn new(
        out: &'a mut dyn Write,
        err: &'a mut dyn Write,
        out_color: bool,
        err_color: bool,
    ) -> Self {
        Self {
            out,
            err,
            out_color,
            err_color,
        }
    }

    /// Colour on a stream when it is a terminal and `NO_COLOR` is unset.
    #[must_use]
    pub fn terminal(out: &'a mut Stdout, err: &'a mut Stderr, env: &Env) -> Self {
        let out_color = out.is_terminal() && !env.no_color;
        let err_color = err.is_terminal() && !env.no_color;
        Self::new(out, err, out_color, err_color)
    }

    pub fn info(&mut self, text: &str, tone: Tone) {
        self.spinner("ℹ", Tone::Blue, text, tone);
    }

    pub fn start(&mut self, text: &str, tone: Tone) {
        self.spinner("-", Tone::Plain, text, tone);
    }

    pub fn succeed(&mut self, text: &str, tone: Tone) {
        self.spinner("✔", Tone::Green, text, tone);
    }

    pub fn fail(&mut self, text: &str, tone: Tone) {
        self.spinner("✖", Tone::Red, text, tone);
    }

    pub fn warn(&mut self, text: &str, tone: Tone) {
        self.spinner("⚠", Tone::Yellow, text, tone);
    }

    /// `text` without its blank lines, each line indented four spaces, as one stdout line.
    /// Empty input prints one empty line.
    pub fn block(&mut self, text: &str, tone: Tone) {
        let lines: Vec<String> = text
            .split('\n')
            .filter(|line| !line.trim().is_empty())
            .map(|line| format!("    {line}"))
            .collect();
        self.print(&lines.join("\n"), tone);
    }

    /// One stdout line.
    pub fn print(&mut self, line: &str, tone: Tone) {
        let text = paint(line, tone, self.out_color);
        emit(self.out, &text);
    }

    /// One stderr line.
    pub fn eprint(&mut self, line: &str, tone: Tone) {
        let text = paint(line, tone, self.err_color);
        emit(self.err, &text);
    }

    /// Hand these to compact-mock only when they are the real unbuffered fds; its compiler
    /// child writes fd 2 directly.
    pub fn streams(&mut self) -> (&mut dyn Write, &mut dyn Write) {
        (&mut *self.out, &mut *self.err)
    }

    /// Flushes both streams, so nothing is reordered against a child that inherits them.
    pub fn flush(&mut self) {
        let _ = self.out.flush();
        let _ = self.err.flush();
    }

    fn spinner(&mut self, symbol: &str, symbol_tone: Tone, text: &str, tone: Tone) {
        let line = format!(
            "{} {}",
            paint(symbol, symbol_tone, self.err_color),
            paint(text, tone, self.err_color)
        );
        emit(self.err, &line);
    }
}

/// `text` in `tone`, line by line, when `color` is on.
fn paint(text: &str, tone: Tone, color: bool) -> String {
    match tone.style().filter(|_| color) {
        Some(style) => text
            .split('\n')
            .map(|line| format!("{}{line}{}", style.render(), style.render_reset()))
            .collect::<Vec<_>>()
            .join("\n"),
        None => text.to_owned(),
    }
}

/// Drops write errors, so these lines never change the exit code. The in-process mock
/// build does not: a failed write ends it with exit 2.
fn emit(writer: &mut dyn Write, text: &str) {
    let _ = writeln!(writer, "{text}");
}

#[cfg(test)]
mod tests {
    use super::{Tone, Ui};

    fn render(color: bool, draw: impl FnOnce(&mut Ui<'_>)) -> (String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut ui = Ui::new(&mut out, &mut err, color, color);
        draw(&mut ui);
        (
            String::from_utf8(out).expect("UTF-8"),
            String::from_utf8(err).expect("UTF-8"),
        )
    }

    #[test]
    fn symbols_blocks_and_colour_follow_the_contract() {
        let (out, err) = render(false, |ui| {
            ui.info("i", Tone::Blue);
            ui.start("s", Tone::Plain);
            ui.succeed("ok", Tone::Green);
            ui.fail("no", Tone::Red);
            ui.warn("w", Tone::Yellow);
            ui.eprint("e", Tone::Red);
            ui.block("a\n\n  \nb", Tone::Cyan);
            ui.print("p", Tone::Gray);
        });

        assert_eq!(err, "ℹ i\n- s\n✔ ok\n✖ no\n⚠ w\ne\n");
        assert_eq!(out, "    a\n    b\np\n");
    }

    #[test]
    fn an_empty_block_prints_one_empty_line() {
        let (out, err) = render(false, |ui| ui.block("", Tone::Cyan));

        assert_eq!(out, "\n");
        assert_eq!(err, "");
    }

    #[test]
    fn colour_wraps_the_symbol_and_each_line_of_text() {
        let (out, err) = render(true, |ui| {
            ui.fail("x", Tone::Red);
            ui.start("y", Tone::Plain);
            ui.block("a\nb", Tone::Cyan);
        });

        assert_eq!(err, "\u{1b}[31m✖\u{1b}[0m \u{1b}[31mx\u{1b}[0m\n- y\n");
        assert_eq!(out, "\u{1b}[36m    a\u{1b}[0m\n\u{1b}[36m    b\u{1b}[0m\n");
    }

    #[test]
    fn no_colour_writes_no_escape() {
        let (out, err) = render(false, |ui| {
            ui.info("x", Tone::Blue);
            ui.block("y", Tone::Gray);
        });

        assert!(!out.contains('\u{1b}') && !err.contains('\u{1b}'));
    }
}

use std::io::{IsTerminal, Write};
use std::sync::OnceLock;
use std::time::Instant;

use indicatif::{MultiProgress, ProgressBar, ProgressDrawTarget, ProgressStyle};

/// Global verbosity/color settings for terminal output.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ui {
    pub(crate) quiet: bool,
    pub(crate) verbose: u8,
    color: bool,
}

impl Ui {
    pub(crate) fn new(quiet: bool, verbose: u8, color_choice: ColorChoice) -> Self {
        let color = match color_choice {
            ColorChoice::Always => true,
            ColorChoice::Never => false,
            ColorChoice::Auto => {
                let env_color = std::env::var_os("SPROCKET_TERM_COLOR")
                    .or_else(|| std::env::var_os("CARGO_TERM_COLOR"));
                match env_color.as_deref().and_then(|s| s.to_str()) {
                    Some("always") => true,
                    Some("never") => false,
                    _ => {
                        std::env::var_os("NO_COLOR").is_none()
                            && std::env::var_os("TERM").is_none_or(|t| t != "dumb")
                            && std::io::stderr().is_terminal()
                    }
                }
            }
        };
        Self {
            quiet,
            verbose,
            color,
        }
    }

    pub(crate) const fn is_color(self) -> bool {
        self.color
    }

    fn paint(self, code: &str, text: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }

    pub(crate) fn status(self, action: &str, message: &str) {
        if self.quiet {
            return;
        }
        let action = self.paint("1;32", &format!("{action:>12}"));
        let mut stderr = std::io::stderr().lock();
        let _ = writeln!(stderr, "{action} {message}");
    }

    pub(crate) fn verbose(self, message: &str) {
        if self.quiet || self.verbose == 0 {
            return;
        }
        let mut stderr = std::io::stderr().lock();
        let _ = writeln!(stderr, "{message}");
    }

    pub(crate) fn finish(self, profile: &str, started: Instant) {
        if self.quiet {
            return;
        }
        let label = match profile {
            "release" => "`release` profile [optimized]",
            _ => "`dev` profile [unoptimized + debuginfo]",
        };
        let elapsed = format_duration(started.elapsed());
        self.status("Finished", &format!("{label} target(s) in {elapsed}"));
    }

    pub(crate) fn progress_bar(self, len: u64, message: &str) -> ProgressBar {
        if self.quiet || !std::io::stderr().is_terminal() {
            let bar = ProgressBar::hidden();
            bar.set_message(message.to_owned());
            return bar;
        }
        let bar = ProgressBar::with_draw_target(Some(len), ProgressDrawTarget::hidden());
        let style = ProgressStyle::with_template(
            "{spinner:.green} {msg} [{bar:32.cyan/blue}] {bytes}/{total_bytes} ({eta})",
        )
        .unwrap_or_else(|_| ProgressStyle::default_bar());
        bar.set_style(style);
        bar.set_message(message.to_owned());
        multi_progress().add(bar)
    }

    pub(crate) fn spinner(self, message: &str) -> ProgressBar {
        if self.quiet || !std::io::stderr().is_terminal() {
            let bar = ProgressBar::hidden();
            bar.set_message(message.to_owned());
            return bar;
        }
        let bar = ProgressBar::with_draw_target(None, ProgressDrawTarget::hidden());
        let style = ProgressStyle::with_template("{spinner:.green} {msg}")
            .unwrap_or_else(|_| ProgressStyle::default_spinner());
        bar.set_style(style);
        bar.enable_steady_tick(std::time::Duration::from_millis(100));
        bar.set_message(message.to_owned());
        multi_progress().add(bar)
    }
}

fn multi_progress() -> &'static MultiProgress {
    static MULTI: OnceLock<MultiProgress> = OnceLock::new();
    MULTI.get_or_init(|| MultiProgress::with_draw_target(ProgressDrawTarget::stderr()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum ColorChoice {
    Auto,
    Always,
    Never,
}

pub(crate) fn format_duration(duration: std::time::Duration) -> String {
    let secs = duration.as_secs();
    if secs < 60 {
        format!("{:.2}s", duration.as_secs_f64())
    } else {
        let minutes = secs / 60;
        let rem = std::time::Duration::new(secs % 60, duration.subsec_nanos());
        format!("{minutes}m {:.2}s", rem.as_secs_f64())
    }
}

/// Print a Cargo-style error chain to stderr.
pub(crate) fn print_error(error: &anyhow::Error, color: bool) {
    let red = if color {
        "\x1b[1;31merror:\x1b[0m"
    } else {
        "error:"
    };
    let mut stderr = std::io::stderr().lock();
    let _ = writeln!(stderr, "{red} {error}");
    let causes: Vec<_> = error.chain().skip(1).collect();
    if !causes.is_empty() {
        let _ = writeln!(stderr);
        let _ = writeln!(stderr, "Caused by:");
        if causes.len() == 1 {
            let _ = writeln!(stderr, "  {}", causes[0]);
        } else {
            for (index, cause) in causes.iter().enumerate() {
                let _ = writeln!(stderr, "  {index}: {cause}");
            }
        }
    }
}

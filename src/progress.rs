use colored::Colorize;
use std::io::{IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[cfg(test)]
#[path = "progress_tests.rs"]
mod tests;

const BRAILLE_FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub struct SpinnerState {
    message: Mutex<String>,
    start_time: Instant,
    active: AtomicBool,
}

#[derive(Clone)]
pub struct ProgressHandle {
    state: Arc<SpinnerState>,
    thread: Option<std::thread::Thread>,
}

impl ProgressHandle {
    pub fn set_message(&self, message: impl Into<String>) {
        if let Ok(mut lock) = self.state.message.lock() {
            *lock = message.into();
        }
        if let Some(ref t) = self.thread {
            t.unpark();
        }
    }

    pub fn elapsed(&self) -> Duration {
        self.state.start_time.elapsed()
    }
}

pub struct Spinner {
    state: Arc<SpinnerState>,
    thread: Option<std::thread::JoinHandle<()>>,
    is_tty: bool,
}

impl Spinner {
    pub fn new(message: impl Into<String>) -> Self {
        let msg = message.into();
        let is_tty = is_terminal_enabled();
        let state = Arc::new(SpinnerState {
            message: Mutex::new(msg),
            start_time: Instant::now(),
            active: AtomicBool::new(true),
        });

        let thread = if is_tty {
            spawn_spinner_thread(Arc::clone(&state))
        } else {
            None
        };

        Self {
            state,
            thread,
            is_tty,
        }
    }

    /// Creates a spinner only on interactive terminals (silent for pipes, `--json`, and tests).
    pub fn new_interactive(message: impl Into<String>) -> Option<Self> {
        is_terminal_enabled().then(|| Self::new(message))
    }

    pub fn handle(&self) -> ProgressHandle {
        ProgressHandle {
            state: Arc::clone(&self.state),
            thread: self.thread.as_ref().map(|t| t.thread().clone()),
        }
    }

    pub fn set_message(&self, message: impl Into<String>) {
        if let Ok(mut lock) = self.state.message.lock() {
            *lock = message.into();
        }
        if let Some(ref t) = self.thread {
            t.thread().unpark();
        }
    }

    pub fn elapsed(&self) -> Duration {
        self.state.start_time.elapsed()
    }

    pub fn finish_and_clear(&mut self) {
        self.stop();
        if self.is_tty {
            eprint!("\r\x1b[2K");
            let _ = std::io::stderr().flush();
        }
    }

    pub fn success(&mut self, message: impl AsRef<str>) {
        let elapsed = self.stop();
        let elapsed_str = format_elapsed(elapsed);
        if self.is_tty {
            eprintln!(
                "\r\x1b[2K{} {} {}",
                "✔".green().bold(),
                message.as_ref(),
                elapsed_str.dimmed()
            );
        } else {
            eprintln!("✔ {} {}", message.as_ref(), elapsed_str);
        }
    }

    pub fn warn(&mut self, message: impl AsRef<str>) {
        let elapsed = self.stop();
        let elapsed_str = format_elapsed(elapsed);
        if self.is_tty {
            eprintln!(
                "\r\x1b[2K{} {} {}",
                "⚠️".yellow().bold(),
                message.as_ref(),
                elapsed_str.dimmed()
            );
        } else {
            eprintln!("⚠️  {} {}", message.as_ref(), elapsed_str);
        }
    }

    pub fn error(&mut self, message: impl AsRef<str>) {
        let elapsed = self.stop();
        let elapsed_str = format_elapsed(elapsed);
        if self.is_tty {
            eprintln!(
                "\r\x1b[2K{} {} {}",
                "✖".red().bold(),
                message.as_ref(),
                elapsed_str.dimmed()
            );
        } else {
            eprintln!("✖ {} {}", message.as_ref(), elapsed_str);
        }
    }

    pub fn println(&self, message: impl AsRef<str>) {
        if self.is_tty {
            eprintln!("\r\x1b[2K{}", message.as_ref());
            if let Some(ref t) = self.thread {
                t.thread().unpark();
            }
        } else {
            eprintln!("{}", message.as_ref());
        }
    }

    fn stop(&mut self) -> Duration {
        self.state.active.store(false, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
        self.state.start_time.elapsed()
    }
}

impl Drop for Spinner {
    fn drop(&mut self) {
        if self.state.active.load(Ordering::Relaxed) {
            self.finish_and_clear();
        }
    }
}

fn is_terminal_enabled() -> bool {
    if std::env::var("DIDER_NO_SPINNER").is_ok() || std::env::var("DIDER_QUIET").is_ok() {
        return false;
    }
    std::io::stderr().is_terminal()
}

fn spawn_spinner_thread(state: Arc<SpinnerState>) -> Option<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name("dider-spinner".to_string())
        .spawn(move || {
            let mut idx = 0;
            while state.active.load(Ordering::Relaxed) {
                let msg = state.message.lock().map(|g| g.clone()).unwrap_or_default();
                let elapsed = state.start_time.elapsed();
                let elapsed_str = format_elapsed(elapsed);
                let frame = BRAILLE_FRAMES[idx % BRAILLE_FRAMES.len()];

                eprint!(
                    "\r\x1b[2K{} {} {}",
                    frame.cyan().bold(),
                    msg,
                    elapsed_str.dimmed()
                );
                let _ = std::io::stderr().flush();

                idx = (idx + 1) % BRAILLE_FRAMES.len();
                std::thread::park_timeout(Duration::from_millis(80));
            }
        })
        .ok()
}

pub fn format_elapsed(elapsed: Duration) -> String {
    let total_secs = elapsed.as_secs_f64();
    if total_secs < 60.0 {
        format!("({:.1}s)", total_secs)
    } else {
        let mins = elapsed.as_secs() / 60;
        let secs = elapsed.as_secs() % 60;
        format!("({}m {}s)", mins, secs)
    }
}

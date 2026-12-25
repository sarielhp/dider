#[tokio::main]
async fn main() -> anyhow::Result<()> {
    install_broken_pipe_handler();
    dider::run_cli().await
}

/// Exits quietly on stdout EPIPE so piping (e.g. `dider -E | head`) never
/// prints a Rust panic backtrace; all other panics delegate to the default hook.
fn install_broken_pipe_handler() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = info.to_string();
        if msg.contains("failed printing to stdout:")
            && (msg.contains("Broken pipe") || msg.contains("os error 32"))
        {
            std::process::exit(0);
        }
        default_hook(info);
    }));
}

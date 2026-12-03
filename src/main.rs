#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dider::run_cli().await
}

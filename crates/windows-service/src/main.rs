//! Endpoint Intelligence service binary. See `ei_windows_service::usage`.

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match ei_windows_service::parse_args(&args) {
        Ok(cli) => {
            if let Err(e) = ei_windows_service::run(cli) {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    }
}

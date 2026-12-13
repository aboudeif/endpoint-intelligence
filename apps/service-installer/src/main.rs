//! Service installer CLI (plan §25): a thin, explicit wrapper over the
//! service lifecycle. Privileged operations (install/uninstall/start/stop)
//! require `--yes`; there is no silent elevation and no default-yes path.
//! The service account comes from configuration (default LocalService,
//! never LocalSystem silently).

use ei_windows_service::{parse_args, run, usage, Command};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("{}", usage());
        eprintln!("\nInstaller commands: install | uninstall | start | stop | status [--config PATH] [--yes]");
        std::process::exit(2);
    }
    match parse_args(&args) {
        Ok(cli) => {
            if matches!(cli.command, Command::Console | Command::Service) {
                eprintln!("the installer only manages the service lifecycle; use the service binary for console/service mode");
                std::process::exit(2);
            }
            match run(cli) {
                Ok(()) => println!("done"),
                Err(e) => {
                    eprintln!("error: {e}");
                    std::process::exit(1);
                }
            }
        }
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    }
}

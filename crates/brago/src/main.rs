use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if args.next().is_some() {
        return usage();
    }
    match first.as_ref().map(|arg| arg.to_str()) {
        None | Some(Some("--help" | "-h")) => {
            println!("Brago — local career journal\n\nUsage: brago [--help | --version]");
            ExitCode::SUCCESS
        }
        Some(Some("--version" | "-V")) => {
            println!("brago {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => usage(),
    }
}

fn usage() -> ExitCode {
    eprintln!("Usage: brago [--help | --version]");
    ExitCode::from(2)
}

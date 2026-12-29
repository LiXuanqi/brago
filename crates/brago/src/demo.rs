use brago_core::{demo, ports::Error, storage::LocalStore};
use std::process::Command;
use tokio::net::TcpListener;

fn open(url: &str) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    let mut command = Command::new("open");
    #[cfg(windows)]
    let mut command = {
        let mut c = Command::new("rundll32.exe");
        c.arg("url.dll,FileProtocolHandler");
        c
    };
    #[cfg(not(any(target_os = "macos", windows)))]
    let mut command = Command::new("xdg-open");
    if command.arg(url).status()?.success() {
        Ok(())
    } else {
        Err(std::io::Error::other("browser launcher failed"))
    }
}

pub async fn run(port: u16, no_open: bool) -> Result<(), Error> {
    let dir = tempfile::Builder::new()
        .prefix("brago-demo-")
        .tempdir()
        .map_err(|_| Error::Internal)?;
    let store = LocalStore::init(dir.path(), "demo")?;
    demo::seed(&store, chrono::Local::now().date_naive())?;
    let listener = TcpListener::bind(("127.0.0.1", port)).await.map_err(|e| {
        eprintln!("{e}");
        Error::Internal
    })?;
    let url = format!(
        "http://{}",
        listener.local_addr().map_err(|_| Error::Internal)?
    );
    eprintln!("Brago demo is running at {url}");
    eprintln!("Sample data only. Press Ctrl+C to stop and discard changes.");
    if !no_open {
        tokio::task::spawn_blocking(move || {
            if open(&url).is_err() {
                eprintln!("Open {url} in your browser.")
            }
        });
    }
    tokio::select! {
        result=brago_server::serve_demo(listener,store)=>result,
        result=tokio::signal::ctrl_c()=>result,
    }
    .map_err(|_| Error::Internal)
}

//! Stage synthetic GitHub and Slack discoveries in a disposable demo workspace.
use brago_core::{demo, storage::LocalStore};
use std::path::Path;

fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("Pass the path to a copy of the demo workspace");
    let store = LocalStore::open(Path::new(&path)).unwrap();
    let id =
        demo::stage(&store, chrono::TimeDelta::zero()).expect("Use a disposable demo workspace");
    println!("/backfill/{id}");
}

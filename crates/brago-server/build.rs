fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var_os("CARGO_FEATURE_UI").is_some() {
        println!("cargo:rerun-if-changed=dist");
        assert!(
            std::path::Path::new("dist/index.html").is_file(),
            "Run npm ci --prefix web and npm run build --prefix web before enabling ui"
        );
    }
}

# Brago

A local-first career journal for people and coding agents.

## Build the foundation

Install stable Rust with rustfmt and Clippy. From the repository root run:

```sh
cargo run --locked -p brago -- --version
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

M0 establishes contracts. Only help and version are wired up in the binary.
The CLI, HTTP server and MCP adapter are designed to depend on `brago-core`.
The core must remain independent of the interface frameworks.

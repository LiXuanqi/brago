# Brago releases

Read [the release guide](docs/releasing.md) before changing crate versions or publishing to crates.io. Use `python3 scripts/version.py --bump VERSION` to update all four crates together.

Pushing a matching version tag triggers public release of all four crates. A normal push to `main` runs CI without publishing.

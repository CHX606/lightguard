# Releasing

1. Update the version in `Cargo.toml` only.
2. Run `cargo fmt --all -- --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --release --locked`, and `cargo build --release --locked`.
3. Update `CHANGELOG.md`: add the new version with its date and move the `[Unreleased]` entries under it.
4. Commit the changes.
5. Tag the commit as `vX.Y.Z`.
6. Push the tag with `git push origin vX.Y.Z`.
7. Verify the release workflow, GitHub Release assets, and checksums with `sha256sum --check --ignore-missing SHA256SUMS`.

Automation publishes tarballs, `.deb` packages, and `SHA256SUMS` when tags matching `v*` are pushed.

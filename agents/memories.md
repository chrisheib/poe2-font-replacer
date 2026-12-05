# Environment notes

- On this NixOS machine, the system Rust commands may be nonfunctional wrappers.
  Use `nix-shell` for Rust and GCC.
- Cargo may be configured to use a shared target directory outside the project.
  The project shell sets `CARGO_TARGET_DIR` locally to avoid writing there.

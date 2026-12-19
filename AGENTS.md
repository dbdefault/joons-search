# AGENTS.md — joons-search

- Repository: `joons-search` (MIT, Rust edition 2024, `Cargo.lock` committed).
- Work on feature branches and submit Draft PRs. Do not commit directly to `main`.
- Keep every upstream program exposed as its own tool with the program name visible in the tool name.
- Never merge results across engines or tools.
- Never add automatic failover, retries, or region auto-detection.
- Verify with `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --locked`, and JOONS Developer contract checks before reporting.

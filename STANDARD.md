# STANDARD.md — joons-search (JOONS 3.0)

1. Pure upstream pass-through only. Never add custom ranking, scoring, deduplication, merging, query rewriting, or summarization.
2. Explicit tool and region selection only. Never auto-switch between China (`search.searxng_cn`) and Global (`search.searxng_global`), or between `seattle` and `frankfurt`.
3. Never swallow errors. Return HTTP status, raw response body (including `unresponsive_engines`), CLI `exit_code`, `stdout`, `stderr`, and elapsed milliseconds verbatim.
4. Internal network binding only (`127.0.0.1` or private Tailscale/Docker bridge). No public exposure of unauthenticated upstream APIs.
5. Zero external Rust crate dependencies where `std` suffices. Keep `Cargo.lock` committed.
6. Mandatory checks before PR: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --locked`.

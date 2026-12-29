---
name: rust-quality
description: Quality checklist for Rust changes in this repository. Use after writing or changing Rust code, before calling the work done.
---

1. Run `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.
   Fix the cause of a lint; an `allow` needs a comment saying why.
2. Reread the diff:
   - Errors carry context naming the file or argument. No `unwrap` outside
     tests, no ignored `Result` except best-effort cleanup.
   - An I/O error is not treated as "file does not exist".
   - File changes follow the crash-safety rules in `AGENTS.md`.
   - No abstraction, option or dependency without a present use.
   - Comments explain why, not what.
3. New behaviour has a test that fails without it, including the interrupted
   or refused case for anything that moves or deletes files.
4. For import or switch changes, also import real installations into a
   temporary folder, switch both ways and run `verify`.

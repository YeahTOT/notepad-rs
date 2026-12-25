# Contributing to Notepad-- RS

Thank you for your interest in contributing to **Notepad-- RS**!

## Development Workflow

1. Fork the repository and create a feature branch from `main`.
2. Ensure Rust `1.80+` is installed (`rustfmt` and `clippy` components enabled).
3. Keep business logic cleanly separated in the appropriate backend crate (`ndd-core`, `ndd-search`, `ndd-syntax`, `ndd-bigfile`, `ndd-hex`, `ndd-diff`, `ndd-tools`, `ndd-plugin`, `ndd-config`) rather than coupling algorithms into `ndd-app`.
4. Add unit or integration tests for every new feature or bug fix.

## Quality Gates

Before opening a Pull Request, please run:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Coding Standards

- Follow standard `rustfmt` formatting.
- Zero compiler or `clippy::all` warnings.
- Avoid `unsafe` code; where required for OS-level `mmap` in `ndd-bigfile` or `ndd-hex`, keep it tightly isolated with an explicit `#[allow(unsafe_code)]` and safety rationale.
- Never panic on untrusted or malformed user files (invalid UTF-8, truncated binary files, invalid regex, malformed JSON/XML).

## License

By contributing, you agree that your contributions will be licensed under the project's [GPL-3.0-or-later](LICENSE) license.

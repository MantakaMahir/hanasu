# tinyasr

The source of [tinyasr](https://github.com/dkaraush/tinyasr) at commit
`c2e03f26442ab2e4b9e14c3919a85eede2f86d84` (December 29, 2026), under the Apache License 2.0
in `LICENSE`. `Cargo.toml` is shortened to what Hanasu builds. `src/` has one change: `block()`
in `kernels.rs` adds before it subtracts when it works out `o0`, because the other order
overflows and panics in debug builds on ARM processors with i8mm.

It is copied here for two reasons:

- Version 0.1.0 on crates.io was published under GPL-3.0-or-later. The project moved to
  Apache 2.0 on December 29, 2026, so use that commit or a later one.
- The repository holds about 2 GB of model files, which a Git dependency would download on
  every fresh build.

To update it, copy `src/` and `LICENSE` from a newer commit, change the commit above, and
check that the license is still Apache 2.0 and whether the change is still needed.

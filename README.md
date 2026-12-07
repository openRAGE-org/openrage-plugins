# OpenRAGE plugins

Sandboxed WebAssembly plugins for [OpenRAGE](https://github.com/Two-Play/openRAGE),
and the SDK to write your own. How to write one: **[Writing plugins](https://openrage.dev/plugins/)**.

| Folder | |
|---|---|
| `sdk/` | `openrage-plugin-sdk`: write plugins in Rust |
| `examples/strings/` | example: the readable text in any file, as a preview and an export (also of whole folders) |
| `examples/gxt2-patch/` | example: applies an OpenIV `.oxt` text file to a `.gxt2`, writing into the `mods` folder |
| `examples/obj-tools/` | example: exports game models as OBJ with PNG textures (`load-model`), shows `.obj` in 3D, replaces an Enhanced `.ydr` with an OBJ (`build-model`) |
| `examples/hex-tools/` | example: a tool with a window of its own (Tools menu): a number converter with RAGE hashes; plus a hex dump export |
| `gta6-decompiler/` | GTA VI scripts (`.#script`) as C-like code |
| `host-tests/` | runs the plugins in OpenRAGE's real host (not shipped) |

OpenRAGE's release archives come with the examples and the decompiler built in.

## Building

```sh
rustup target add wasm32-wasip2   # rust-toolchain.toml does this for you with rustup
cargo build --release --target wasm32-wasip2
openrage plugin pack examples/strings --wasm target/wasm32-wasip2/release/strings.wasm   # → strings-0.1.0.orp
openrage plugin install strings-0.1.0.orp && openrage plugin enable strings
```

## Using the SDK in your own plugin

```toml
[lib]
crate-type = ["cdylib"]

[dependencies]
openrage-plugin-sdk = { git = "https://github.com/openRAGE-org/openrage-plugins" }
```

The interface is [`sdk/wit/plugin.wit`](sdk/wit/plugin.wit), a copy of the one
in OpenRAGE (`crates/openrage-plugins/wit/plugin.wit`); CI checks that both are
the same.

## Testing

```sh
cargo test                                         # the plugins' own unit tests
cargo test --manifest-path host-tests/Cargo.toml   # the plugins in OpenRAGE's host (its develop branch)
```

## Licence

Everything here is licensed under MIT OR Apache-2.0
([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)), unlike OpenRAGE
itself (GPL-3.0-only), so plugins may use any licence.

# Acknowledgments

The desktop layout and controls take inspiration from [Handy](https://github.com/cjpais/Handy), an MIT-licensed speech-to-text project by CJ Pais. Its [clipboard implementation](https://github.com/cjpais/Handy/blob/main/src-tauri/src/clipboard.rs) informed the delay between writing to the clipboard and sending the paste shortcut. The recording experience also takes cues from [OpenWhispr](https://github.com/OpenWhispr/openwhispr).

The bundled EB Garamond and Figtree fonts are distributed under the SIL Open Font License; their notices are in `ui/fonts/`.

The Windows installer is built with [Inno Setup](https://jrsoftware.org/inno-setup/) and includes Microsoft's [WebView2 Evergreen Bootstrapper](https://learn.microsoft.com/microsoft-edge/webview2/concepts/distribution).

[THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt) contains the notices for the Rust dependencies in the Windows and Linux binaries. Regenerate it after dependency changes with [cargo-about](https://github.com/EmbarkStudios/cargo-about):

```sh
cargo about generate --locked --fail --config scripts/licenses.toml \
  --target x86_64-pc-windows-msvc --target x86_64-unknown-linux-gnu \
  --target aarch64-unknown-linux-gnu scripts/licenses.hbs -o THIRD-PARTY-LICENSES.txt
```

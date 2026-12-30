# Third-party notices

The bundled Inter font is distributed under the SIL Open Font License; its notice is in `ui/fonts/`.

On-device transcription uses [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) (MIT). The model list in `assets/models.json` is derived from the catalog of [Handy](https://github.com/cjpais/Handy) (MIT, Copyright (c) CJ Pais). The TinyASR models run on [tinyasr](https://github.com/dkaraush/tinyasr) (Apache 2.0), whose source and license are in `vendor/tinyasr/`. Models are downloaded on request from Hugging Face and keep their own licenses, which Setup shows beside each model.

The instructions for meeting summaries in `src/meetings/assist.rs`, the way calls are noticed, the rules for made-up lines in `src/meetings/made_up.rs`, and reading speaker names from call windows in `src/meetings/callnames` are adapted from [Yogurt](https://github.com/FrigadeHQ/yogurt), by way of Lipikar, under this license:

```text
MIT License

Copyright (c) 2026 Frigade

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

The Windows installer is built with [Inno Setup](https://jrsoftware.org/inno-setup/) and includes Microsoft's [WebView2 Evergreen Bootstrapper](https://learn.microsoft.com/microsoft-edge/webview2/concepts/distribution).

[THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt) contains the notices for the Rust dependencies in the Windows, Linux, and Mac binaries. Regenerate it after dependency changes with [cargo-about](https://github.com/EmbarkStudios/cargo-about):

```sh
cargo about generate --locked --fail --config scripts/licenses.toml \
  --target x86_64-pc-windows-msvc --target x86_64-unknown-linux-gnu \
  --target aarch64-unknown-linux-gnu --target aarch64-apple-darwin scripts/licenses.hbs -o THIRD-PARTY-LICENSES.txt
```

The test clip `tests/fixtures/jfk.wav` is an excerpt from John F. Kennedy’s 1961 inaugural address (public domain), as distributed with [whisper.cpp](https://github.com/ggml-org/whisper.cpp).

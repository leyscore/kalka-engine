# Kalka Engine

An HTML and CSS display engine written in Rust. It opens a page, lays it out and draws it as pixels, without a browser. It powers [Kalka](https://kalka.design), the design tool.

It aims for the same pixels as Chromium: same line breaks, same text edges, same shadows and gradients.

## What it does

- HTML, XHTML and SVG, with CSS layout: blocks, inline text, flexbox, grid, tables, columns, floats, positioning and anchors, vertical and right-to-left writing.
- MathML formulas, form controls (`appearance: base-select` included), initial scroll-snap positions.
- Text shaping, web fonts, colour fonts, hyphenation, ruby.
- Transforms (3D included), filters, masks, blend modes, clip paths, colour spaces.
- PNG, JPEG, GIF, WebP, AVIF, BMP and ICO images, decoded at the size they are seen.
- Live editing: change an attribute, a style or a text, and only the affected areas are redrawn.
- Layout queries: boxes, hit testing, the place of every letter, computed styles, text outlines for export.

There is no JavaScript, no network access and no video playback (the player controls are drawn). Your program hands over the files a page asks for. Drawing runs on the processor.

## How close to Chromium

Measured on 26 December 2026 against Chromium 159, on the display tests of the [web-platform-tests](https://github.com/web-platform-tests/wpt) project for CSS, HTML and SVG:

| | Passed | Share |
| --- | --- | --- |
| The test's own rule **and** at most 1 % of pixels away from Chromium | 17,280 of 17,431 | 99.1 % |
| The test's own rule alone | 17,300 of 17,431 | 99.2 % |
| At most 1 % of pixels away from Chromium | 17,373 of 17,431 | 99.6 % |

These tests are not in the total:

| Left out | Tests |
| --- | --- |
| Need JavaScript | 3,733 |
| Chromium itself does not pass them in our setup | 3,208 |
| Frames, video, canvas or printing | 431 |
| Several possible reference images | 261 |
| Reference missing or special | 49 |

A second list of 944 newer or harder tests (MathML, form controls, scroll snap) is measured with the same rules: 931 pass (98.6 %). The other 13 are Chrome's own permission buttons (`<geolocation>`, `<usermedia>`), which the engine does not draw.

Most of the remaining failures are about content split between columns.

The engine built on a Windows 11 PC draws all 25,597 test images exactly like Linux, pixel for pixel, with the same fonts, and gets the same 17,280. On a Mac (M4, macOS 27), an earlier build of the same day matched 25,595 of them; the last two came from the system's own sine and power functions, which the engine no longer uses. Without those fonts, each system uses its own, as browsers do.

## Use it

```toml
[dependencies]
kalka-engine = { git = "https://github.com/leyscore/kalka-engine" }
```

```rust
// Deeply nested pages need a large stack
std::thread::Builder::new().stack_size(kalka_engine::STACK).spawn(|| {
    // Gives the content of an address, or nothing
    let engine = kalka_engine::Engine::new(|_url| None::<Vec<u8>>);
    let page = kalka_engine::Page::open(&engine, "<h1>Hello</h1>", "app://page", 390.0, 844.0);

    // Premultiplied RGBA
    let mut pixels = vec![0u8; 390 * 844 * 4];
    page.paint(0, 0, 390, 844, 1.0, &mut pixels);
});
```

The full guide is in [API.md](API.md) (in French for now), with programs in `examples/`.

From the command line:

```sh
cargo run --release -- shot page.html -o page.png --width 1280 --height 800
```

## Build

A recent stable Rust toolchain is enough. `cargo build --release` gives the fast version, `cargo build --profile essai` a quicker build to iterate with. Speed measurements live in `mesures/`, a separate package.

## Licence

MIT, see [LICENSE](LICENSE). The libraries and data built into the engine keep their own licences, listed in [THIRD-PARTY.md](THIRD-PARTY.md).

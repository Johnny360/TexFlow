<div align="center">

# TexFlow

**A fast, lightweight, open-source texture editor.**

Written in Rust · a single executable · nothing to install

[Download for Windows](https://github.com/Johnny360/TexFlow/releases/latest)

</div>

---

TexFlow is for people who work with game and 3D textures and want to get things done quickly: build an atlas, make a texture seamless, remove the background of an icon, split or pack channels, without opening a heavy editor.

The interface is in **English** and **Portuguese** (chosen from your system language; change it on the welcome screen or in View → Language).

## Features

| | Feature | How to use it |
|---|---|---|
| 🗂️ | **Tabs** | Several documents open at once (`Ctrl+Tab` switches, `Ctrl+W` closes) |
| 🧱 | **Layers** | Visibility, opacity (type or drag the % right on the layer row), locks (everything, or only the position / only the size, in Properties), reorder, duplicate, merge, rename (double-click). Select several with `Shift+click` or by dragging a rectangle on empty space. An arrow folds a layer's adjustments |
| 🌗 | **Blend modes** | Normal, Multiply, Screen, Overlay, Soft light, Add, Subtract, Darken, Lighten and Difference: click the small name next to the lock |
| 🖱️ | **Right-click menu** | On the canvas or the layer list: transform, duplicate, delete, flip, rotate 90°, blend mode, lock transparency, merge, layer via copy, export |
| 🎭 | **Layer masks** | Hide parts of a layer without erasing pixels. Thumbnail in the list, red outline on the canvas; paint with the brush (reveal) and the eraser (hide) |
| 🎛️ | **Non-destructive adjustments** | Several adjustments per layer, each with its own mask: e.g. in a vegetation atlas, one tint per tree. While an adjustment is open, every selection is **added to its mask** (`Alt` subtracts), like in Photoshop. The adjustment header has icons to paint the mask, use the selection as mask, invert, apply to the whole layer, save a preset and apply to pixels |
| 🔖 | **Adjustment presets** | Save a layer's adjustments and apply them to any other texture (Image → Adjustment presets); export/import them as `.tfpreset` |
| ⬚ | **Selection** (`M`) | Rectangle, ellipse, freehand lasso and polygonal lasso in the top bar (`L` switches between the lassos). The outline is animated ("marching ants"). Turn it into an adjustment or layer mask, a new layer (`Ctrl+J`), cut it to a new layer (`Ctrl+Shift+J`) or **crop the image** to it (the **Crop** button in the top bar, `Ctrl+Shift+X`) |
| ✋ | **Move the selection** | With the Move tool, drag from inside the selection to move just those pixels |
| 🌈 | **Gradient** (`D`) | Drag like in Photoshop: linear or radial, from the primary to the secondary color or to transparent. Respects the selection |
| 🔷 | **Shapes** (`U`) | Rectangle (with rounded corners) and ellipse; fill with a color or a gradient (any **angle**, or radial), and a stroke, together or separately. Shapes **stay editable**, even after being rotated: with the shape layer active, the top bar changes its colors, gradient, stroke and corners; resizing redraws it without losing sharpness |
| 🔤 | **Text** (`Y`) | Click to write and type right on the canvas (a box and a blinking cursor show where); click a text to put the cursor there, double-click selects it all, `Esc` finishes. Any installed font (with search), size, bold, italic, color, alignment, line and letter spacing, **rotation** and **arc** (text bent along a circle, like the name on a round badge). Text stays editable after moving, resizing and rotating. **PSD text layers come in editable**, with their font when it is installed (PSD files do not carry fonts: a missing one is shown with a warning and drawn with a default font) |
| 🔒 | **Lock transparency** | Brush, bucket and gradient change only the color: great for recoloring imported icons. The **Colorize** quick action does it with the primary color |
| 📐 | **Transform** (`Ctrl+T`) | Corner and side handles: `Shift` keeps the aspect ratio, `Ctrl`/`Alt` scales from the center; drag just outside the box to rotate (`Shift` = 15°). A rotated layer **remembers its angle**: Transform opens turned the same way, and each new transform starts from the original pixels (no loss from resampling again). Also by values (W, H, %, angle). A **knob** above the box rotates. **Double-click** an image (Move tool) opens Transform; double-click inside the box applies. Clicking another layer's image switches to it. **Stretch** or **Crop**: in crop mode, resizing cuts or extends the area without distorting the image |
| 🧲 | **Snap** | When moving and resizing (also in Transform), images stick to each other's edges and to the canvas; an **orange line** shows the snap |
| #️⃣ | **Grid** (`Ctrl+'`) | Reference grid in columns × rows or in N px squares; with "Snap to grid", moving and resizing stick to the lines |
| 🚧 | **No overlap** | Images don't pass through each other when dragged; a **red lock** shows where it stopped |
| 🔲 | **Arrange as atlas** | Compact (MaxRects), **horizontal strips** (trim sheet), **vertical strips** or **grid**. Layers with a locked position stay where they are and the others are arranged around them, so new images can be added to a finished atlas. It can fill a strip by repeating the texture (shrunk to fit N times) or by stretching, and use only the selected layers |
| 🔂 | **Repeat / clone** | Repeats the layer **at the size shown on screen** to the side, below or both ways, until it fills the canvas or N times (the layer grows with the copies). Opens in a side window you can move, with a live preview on the canvas |
| 💾 | **Autosave** | Every few minutes (File menu, on by default) a copy of the documents with unsaved changes is kept apart from your files. If TexFlow closes without saving them, it offers them back the next time it opens |
| ⬆️ | **Updates** | When TexFlow opens it asks GitHub for a newer version. A highlighted button shows it, and on the welcome screen a window with what is new opens by itself. *Download and install* replaces `texflow.exe` in its folder (after the open documents are saved) and restarts with your files open again. Turn it off in Help |
| 📏 | **Resize, rotate and flip** | The whole image or the selected layers |
| ♾️ | **Seamless maker** | Makes the layer (or just the selected area) tile horizontally, vertically or both, with a tiled preview. Good for trim sheets: select one strip at a time |
| 🔁 | **Tiled preview** | Shows the document 3×3 on the canvas to check the seams (`Shift+T`). There is also a **final texture preview** in a corner, and a button to hide what lies outside the canvas |
| 🪟 | **Flexible layout** | Borderless window (buttons in the app's theme). The layers panel docks right, left or floats: drag it by the ⠿ grip and drop it on an edge to dock. Adjustable divider between the list and the properties |
| ❔ | **Help on demand** | The **?** buttons show instructions only when you need them |
| 🎚️ | **Fine sliders** | Hold `Shift` while dragging for fine control, like in Blender |
| 🏁 | **Transparency background** | Dark checkerboard, light checkerboard, black or white (in the status bar); pixelated or smooth zoom |
| 🎚️ | **Image adjustments** | Brightness, contrast, exposure, hue, saturation, gamma, levels and invert, with live preview, in a window you can move without blocking zoom. On the active layer, on all layers or only inside the selection |
| 🎨 | **Color picker** | Saturation/value square, hue, alpha, **hex** code (with copy), RGBA, recent colors and a palette |
| 🪄 | **Remove background by color** | A white icon on a black background becomes white with transparency, keeping soft edges. Has controls, **Smooth edges** + **Hardness** (smooth but firm edges, no jaggies) and a **non-destructive** mode that creates a mask |
| 🧪 | **Channels** | Extract R, G, B, A or luminance to a layer (e.g. use only the alpha). **Pack channels** (File, Channels or quick actions): each R, G, B, A channel gets a layer, a file from your computer or a constant value, with a preview per channel and ready-made layouts (ORM, Unity HDRP mask map, URP Metallic+Smoothness). Creates a layer or a new texture |
| 🖌️ | **Painting** | Brush and eraser with size, hardness and flow; paint bucket with tolerance; eyedropper. Painting on a shape or text asks first, since it turns it into plain pixels (with "Don't show this again") |
| 🎨 | **Fill with a solid color** | On the layer or only in the selection |
| 📋 | **Copy and paste** | `Ctrl+C`, `Ctrl+X`, `Ctrl+V`, including images copied from other programs |
| 💾 | **`.texf` projects** | Keep layers, positions, opacity, blend modes, masks, adjustments, editable shapes and text, and the angle of rotated layers |
| 📂 | **Opens** | PNG, JPG, TGA, BMP, TIFF, WebP, DDS, GIF, ICO, HDR, EXR, QOI and **PSD** (with layers) |
| 📤 | **Exports** | PNG, JPG (with quality), TGA, BMP, TIFF, WebP; the whole document, the active layer or **just the selection** (File → Export selection, `Ctrl+Alt+E`) |
| ↩️ | **Undo / redo** | `Ctrl+Z` / `Ctrl+Y` |

To import images as layers, just drag them onto the window. Then **Arrange atlas** lays everything out.

## Shortcuts

| Key | Action | Key | Action |
|---|---|---|---|
| `V` | Move | `Ctrl+N` | New document |
| `T` / `Ctrl+T` | Transform | `Enter` / `Esc` | Apply / cancel transform |
| `L` | Lasso (switches freehand / polygonal) | `Backspace` | Removes the last lasso point |
| `D` | Gradient | `U` / `Y` | Shapes / Text |
| `M` | Selection | `Ctrl+O` | Open |
| `B` | Brush | `Ctrl+Shift+I` | Import as layers |
| `E` | Eraser | `Ctrl+S` / `Ctrl+Shift+S` | Save / Save as |
| `G` | Paint bucket | `Ctrl+E` / `Ctrl+Shift+E` | Export image / layer |
| `I` | Eyedropper | `Ctrl+A` / `Ctrl+D` / `Ctrl+I` | Select all / deselect / invert |
| `H` or `Space` | Hand | `Ctrl+J` / `Ctrl+Shift+J` | Duplicate (or layer via copy) / layer via cut |
| `[` / `]` | Brush size | `Ctrl+0` / `Ctrl+1` | Fit / 100% |
| `X` | Swap colors | `Del` | Clear content |
| `Shift+T` | Tiled preview | `Shift` while moving | Lock axis |
| `Ctrl+'` | Show / hide the grid | `Shift` / `Alt` while selecting | Add to / subtract from the selection or mask |
| `Ctrl+Shift+X` | Crop the image to the selection | | |

The mouse wheel zooms and the middle button pans. If the window is narrow, the wheel over the options bar scrolls it sideways.

## The `.texf` format

A `.texf` is a plain ZIP, easy to inspect and to read from other tools:

```
manifest.json      document size and the list of layers (name, position, opacity, …)
layers/<n>.png     pixels of each layer
masks/<n>.png      masks, when there are any
adjustments/<n>_<m>.png  masks of the non-destructive adjustments
frames/<n>.png     original pixels of rotated layers, to transform them again without loss
thumbnail.png      document thumbnail
```

## Building

Requires [Rust](https://rustup.rs) 1.88 or newer.

```sh
git clone https://github.com/Johnny360/TexFlow
cd TexFlow
cargo run --release
```

The executable ends up in `target/release/texflow(.exe)`. You can also open files directly: `texflow texture.png project.texf`.

```sh
cargo test   # tests of the image operations
```

## Architecture

```
src/
  main.rs        window (eframe)
  app.rs         state, menus, shortcuts, files
  canvas.rs      GPU drawing (one texture per layer) and tools
  panels.rs      tabs, toolbar, layers, status bar
  dialogs.rs     new document, adjustments, remove background, seamless, channels, atlas
  doc.rs         document, layers, selection, undo/redo, compositing
  i18n.rs        interface language (English / Portuguese) and the tr! macro
  io.rs          open/save/export, PSD and .texf
  psd_text.rs    reads the text of PSD type layers
  text.rs        text layers: system fonts and drawing
  theme.rs       look
  widgets.rs     sliders with fine control (Shift), color picker, "?" help button
  ops/           image operations without UI (testable): adjust, alpha, atlas, channels, paint, seamless, transform
```

Main libraries: [egui/eframe](https://github.com/emilk/egui) (interface), [image](https://github.com/image-rs/image) (formats), [psd](https://github.com/chinedufn/psd), [rayon](https://github.com/rayon-rs/rayon), [zip](https://github.com/zip-rs/zip2), [rfd](https://github.com/PolyMeilex/rfd), [sys-locale](https://github.com/1Password/sys-locale), [fontdb](https://github.com/RazrFalcon/fontdb), [ab_glyph](https://github.com/alexheretic/ab-glyph) and [egui-phosphor](https://github.com/amPerl/egui-phosphor) (icons).

Contributions are welcome: open an issue or a pull request. UI texts are written in both languages where they are used, e.g. `tr!("Open", "Abrir")`.

## License

Licensed under your choice of [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE).

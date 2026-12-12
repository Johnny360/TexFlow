//! Opening, saving and exporting: images, PSD, and TexFlow projects (.texf).
//!
//! A `.texf` file is a ZIP archive:
//! ```text
//! manifest.json      document size and layer list (name, position, opacity, …)
//! layers/<n>.png     pixels of each layer
//! masks/<n>.png      layer masks, when present
//! thumbnail.png      small preview of the flattened document
//! ```
//! Being plain ZIP + PNG + JSON, it is easy to inspect and to read from other tools.

use std::io::{Cursor, Read, Write};
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use image::{DynamicImage, GrayImage, ImageFormat, RgbaImage};
use serde::{Deserialize, Serialize};

use crate::doc::{Adjustment, Document, Layer};

pub const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "tga", "bmp", "tif", "tiff", "webp", "dds", "gif", "ico", "hdr", "exr", "qoi"];
pub const EXPORT_EXTENSIONS: &[&str] = &["png", "jpg", "tga", "bmp", "tiff", "webp"];

fn file_stem(path: &Path) -> String {
    path.file_stem().and_then(|s| s.to_str()).unwrap_or(tr!("Untitled", "Sem título")).to_owned()
}

fn ext(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// Opens any supported file as a new document.
pub fn open(path: &Path) -> Result<Document> {
    let mut doc = match ext(path).as_str() {
        "texf" => load_texf(path)?,
        "psd" => load_psd(path)?,
        _ => {
            let img = load_image(path)?;
            Document::with_layer(file_stem(path), Layer::new(file_stem(path), img))
        }
    };
    doc.name = file_stem(path);
    if ext(path) == "texf" {
        doc.path = Some(path.to_owned());
    }
    Ok(doc)
}

/// Loads a file as layers to add to an existing document.
pub fn load_layers(path: &Path) -> Result<Vec<Layer>> {
    match ext(path).as_str() {
        "psd" | "texf" => Ok(open(path)?.layers),
        _ => Ok(vec![Layer::new(file_stem(path), load_image(path)?)]),
    }
}

pub fn load_image(path: &Path) -> Result<RgbaImage> {
    let img = image::ImageReader::open(path)
        .with_context(|| tr!("could not open {}", "não foi possível abrir {}", path.display()))?
        .with_guessed_format()?
        .decode()
        .with_context(|| tr!("unsupported format or corrupted file: {}", "formato não suportado ou arquivo corrompido: {}", path.display()))?;
    Ok(img.to_rgba8())
}

pub fn load_psd(path: &Path) -> Result<Document> {
    let bytes = std::fs::read(path)?;
    let psd = psd::Psd::from_bytes(&bytes).map_err(|e| anyhow::anyhow!(tr!("invalid PSD: {e}", "PSD inválido: {e}";)))?;
    let (w, h) = (psd.width(), psd.height());
    let mut doc = Document::new(file_stem(path), w, h);
    // Text layers: the crate only gives their pixels; the text itself is read separately.
    let mut texts = crate::psd_text::read(&bytes);
    for l in psd.layers() {
        // The crate returns each layer at full canvas size; crop it to the layer bounds.
        let full = RgbaImage::from_raw(w, h, l.rgba()).context(tr!("PSD layer with an invalid size", "camada PSD com tamanho inválido"))?;
        let x0 = l.layer_left().clamp(0, w as i32);
        let y0 = l.layer_top().clamp(0, h as i32);
        let x1 = l.layer_right().clamp(0, w as i32);
        let y1 = l.layer_bottom().clamp(0, h as i32);
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let img = image::imageops::crop_imm(&full, x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32).to_image();
        let mut layer = Layer::new(l.name(), img);
        layer.x = x0;
        layer.y = y0;
        layer.visible = l.visible();
        layer.opacity = l.opacity() as f32 / 255.0;
        if let Some(k) = texts.iter().position(|t| t.name == l.name()) {
            // The pixels stay as Photoshop drew them until the text is edited.
            let mut t = texts.remove(k);
            t.text.offset = ((t.anchor.0 - x0 as f32).round() as i32, (t.anchor.1 - y0 as f32).round() as i32);
            layer.text = Some(t.text);
        }
        doc.layers.push(layer);
    }
    if doc.layers.is_empty() {
        let flat = RgbaImage::from_raw(w, h, psd.rgba()).context(tr!("PSD has no pixels", "PSD sem pixels"))?;
        doc.layers.push(Layer::new(tr!("Background", "Fundo"), flat));
    }
    doc.active = doc.layers.len() - 1;
    Ok(doc)
}

/// Exports the flattened document. The format comes from the file extension.
pub fn export(img: &RgbaImage, path: &Path, jpeg_quality: u8) -> Result<()> {
    let e = ext(path);
    let dynimg = DynamicImage::ImageRgba8(img.clone());
    match e.as_str() {
        "jpg" | "jpeg" => {
            let rgb = dynimg.to_rgb8();
            let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut f, jpeg_quality).encode_image(&rgb)?;
        }
        "png" | "tga" | "bmp" | "tif" | "tiff" | "webp" | "qoi" => {
            let fmt = ImageFormat::from_extension(&e).context(tr!("unknown format", "formato desconhecido"))?;
            dynimg.save_with_format(path, fmt)?;
        }
        other => bail!(tr!("exporting to .{other} is not supported yet", "exportar para .{other} ainda não é suportado";)),
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    format: String,
    version: u32,
    width: u32,
    height: u32,
    active: usize,
    layers: Vec<LayerEntry>,
}

#[derive(Serialize, Deserialize)]
struct FrameEntry {
    source: String,
    mask: Option<String>,
    w: f32,
    h: f32,
    angle: f32,
}

#[derive(Serialize, Deserialize)]
struct LayerEntry {
    name: String,
    x: i32,
    y: i32,
    visible: bool,
    locked: bool,
    opacity: f32,
    #[serde(default)]
    blend: crate::doc::BlendMode,
    #[serde(default)]
    alpha_locked: bool,
    #[serde(default)]
    shape: Option<crate::ops::paint::ShapeStyle>,
    #[serde(default)]
    text: Option<crate::text::TextData>,
    #[serde(default)]
    lock_move: bool,
    #[serde(default)]
    lock_size: bool,
    /// Unrotated pixels and box of a transformed layer (see `doc::Frame`).
    #[serde(default)]
    frame: Option<FrameEntry>,
    image: String,
    mask: Option<String>,
    #[serde(default)]
    adjustments: Vec<AdjustmentEntry>,
}

#[derive(Serialize, Deserialize)]
struct AdjustmentEntry {
    name: String,
    visible: bool,
    params: crate::ops::adjust::Adjustments,
    mask: Option<String>,
}

fn png_bytes(img: &DynamicImage) -> Result<Vec<u8>> {
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::Png)?;
    Ok(buf.into_inner())
}

pub fn save_texf(doc: &Document, path: &Path) -> Result<()> {
    let tmp = path.with_extension("texf.tmp");
    {
        let file = std::fs::File::create(&tmp)?;
        let mut zip = zip::ZipWriter::new(file);
        // PNG is already compressed; storing avoids wasting time compressing it twice.
        let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let deflated = zip::write::SimpleFileOptions::default();

        let mut entries = Vec::new();
        for (i, l) in doc.layers.iter().enumerate() {
            let image = format!("layers/{i}.png");
            zip.start_file(&image, stored)?;
            zip.write_all(&png_bytes(&DynamicImage::ImageRgba8((*l.image).clone()))?)?;
            let mask = match &l.mask {
                Some(m) => {
                    let name = format!("masks/{i}.png");
                    zip.start_file(&name, stored)?;
                    zip.write_all(&png_bytes(&DynamicImage::ImageLuma8((**m).clone()))?)?;
                    Some(name)
                }
                None => None,
            };
            let mut adjustments = Vec::new();
            for (j, a) in l.adjustments.iter().enumerate() {
                let mask = match &a.mask {
                    Some(m) => {
                        let name = format!("adjustments/{i}_{j}.png");
                        zip.start_file(&name, stored)?;
                        zip.write_all(&png_bytes(&DynamicImage::ImageLuma8((**m).clone()))?)?;
                        Some(name)
                    }
                    None => None,
                };
                adjustments.push(AdjustmentEntry { name: a.name.clone(), visible: a.visible, params: a.params, mask });
            }
            let frame = match l.frame() {
                Some(f) => {
                    let source = format!("frames/{i}.png");
                    zip.start_file(&source, stored)?;
                    zip.write_all(&png_bytes(&DynamicImage::ImageRgba8((*f.source).clone()))?)?;
                    let mask = match &f.mask {
                        Some(m) => {
                            let name = format!("frames/{i}_mask.png");
                            zip.start_file(&name, stored)?;
                            zip.write_all(&png_bytes(&DynamicImage::ImageLuma8((**m).clone()))?)?;
                            Some(name)
                        }
                        None => None,
                    };
                    Some(FrameEntry { source, mask, w: f.w, h: f.h, angle: f.angle })
                }
                None => None,
            };
            entries.push(LayerEntry {
                text: l.text.clone(),
                lock_move: l.lock_move,
                lock_size: l.lock_size,
                frame,
                adjustments,
                name: l.name.clone(),
                x: l.x,
                y: l.y,
                visible: l.visible,
                locked: l.locked,
                opacity: l.opacity,
                blend: l.blend,
                alpha_locked: l.alpha_locked,
                shape: l.shape,
                image,
                mask,
            });
        }

        let thumb = DynamicImage::ImageRgba8(doc.composite()).thumbnail(256, 256);
        zip.start_file("thumbnail.png", stored)?;
        zip.write_all(&png_bytes(&thumb)?)?;

        let manifest = Manifest {
            format: "texflow".into(),
            version: 2,
            width: doc.width,
            height: doc.height,
            active: doc.active,
            layers: entries,
        };
        zip.start_file("manifest.json", deflated)?;
        zip.write_all(serde_json::to_string_pretty(&manifest)?.as_bytes())?;
        zip.finish()?;
    }
    // Replace the old file only once the new one is complete.
    std::fs::rename(&tmp, path)?;
    Ok(())
}

pub fn load_texf(path: &Path) -> Result<Document> {
    let file = std::fs::File::open(path)?;
    let mut zip = zip::ZipArchive::new(file).context(tr!("invalid .texf file", "arquivo .texf inválido"))?;
    let mut read = |name: &str| -> Result<Vec<u8>> {
        let mut f = zip.by_name(name).with_context(|| tr!("{name} is missing from the .texf", "faltando {name} no .texf";))?;
        let mut v = Vec::new();
        f.read_to_end(&mut v)?;
        Ok(v)
    };
    let manifest: Manifest = serde_json::from_slice(&read("manifest.json")?)?;
    if manifest.format != "texflow" {
        bail!(tr!("not a TexFlow project", "não é um projeto TexFlow"));
    }
    if manifest.version > 2 {
        bail!(tr!("project made by a newer version of TexFlow", "projeto criado por uma versão mais nova do TexFlow"));
    }
    let mut doc = Document::new(file_stem(path), manifest.width, manifest.height);
    for e in manifest.layers {
        let img = image::load_from_memory_with_format(&read(&e.image)?, ImageFormat::Png)?.to_rgba8();
        let mut l = Layer::new(e.name, img);
        l.x = e.x;
        l.y = e.y;
        l.visible = e.visible;
        l.locked = e.locked;
        l.opacity = e.opacity;
        l.blend = e.blend;
        l.alpha_locked = e.alpha_locked;
        l.shape = e.shape;
        l.text = e.text;
        l.lock_move = e.lock_move;
        l.lock_size = e.lock_size;
        if let Some(f) = e.frame {
            let source = image::load_from_memory_with_format(&read(&f.source)?, ImageFormat::Png)?.to_rgba8();
            let mask = match f.mask {
                Some(m) => Some(Arc::new(image::load_from_memory_with_format(&read(&m)?, ImageFormat::Png)?.to_luma8())),
                None => None,
            };
            l.frame = Some(crate::doc::Frame { source: Arc::new(source), mask, w: f.w, h: f.h, angle: f.angle });
        }
        if let Some(m) = e.mask {
            let mask: GrayImage = image::load_from_memory_with_format(&read(&m)?, ImageFormat::Png)?.to_luma8();
            l.mask = Some(Arc::new(mask));
        }
        for a in e.adjustments {
            let mask = match a.mask {
                Some(m) => Some(image::load_from_memory_with_format(&read(&m)?, ImageFormat::Png)?.to_luma8()),
                None => None,
            };
            let mut adj = Adjustment::new(a.name, mask);
            adj.visible = a.visible;
            adj.params = a.params;
            l.adjustments.push(adj);
        }
        doc.layers.push(l);
    }
    doc.active = manifest.active.min(doc.layers.len().saturating_sub(1));
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texf_roundtrip() {
        let dir = std::env::temp_dir().join(format!("texflow-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.texf");

        let mut doc = Document::with_layer("t", Layer::filled("fundo", 8, 8, [10, 20, 30, 255]));
        let mut top = Layer::filled("topo", 4, 4, [200, 0, 0, 128]);
        top.x = 2;
        top.y = 3;
        top.opacity = 0.5;
        top.mask = Some(Arc::new(GrayImage::from_pixel(4, 4, image::Luma([77]))));
        let mut adj = Adjustment::new("árvore", Some(GrayImage::from_pixel(4, 4, image::Luma([200]))));
        adj.params.saturation = -0.5;
        top.adjustments.push(adj);
        doc.add_layer(top);
        save_texf(&doc, &path).unwrap();

        let back = load_texf(&path).unwrap();
        assert_eq!((back.width, back.height, back.layers.len()), (8, 8, 2));
        let t = &back.layers[1];
        assert_eq!((t.name.as_str(), t.x, t.y, t.opacity), ("topo", 2, 3, 0.5));
        assert_eq!(t.image.get_pixel(0, 0).0, [200, 0, 0, 128]);
        assert_eq!(t.mask.as_ref().unwrap().get_pixel(1, 1).0, [77]);
        let a = &t.adjustments[0];
        assert_eq!((a.name.as_str(), a.params.saturation), ("árvore", -0.5));
        assert_eq!(a.mask.as_ref().unwrap().get_pixel(0, 0).0, [200]);
        std::fs::remove_dir_all(&dir).ok();
    }
}

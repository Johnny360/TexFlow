//! Reads the text of PSD type layers (the `TySh` block), so imported text stays editable.
//!
//! PSD files do not embed fonts: they only name them (PostScript name). The text is drawn with
//! that font when it is installed, otherwise with a default one; until it is edited the layer
//! keeps the pixels Photoshop saved.

use crate::text::{TextAlign, TextData};

/// The editable text of one PSD layer.
#[derive(Debug, Clone)]
pub struct PsdText {
    /// Layer name, to match the layer read by the `psd` crate.
    pub name: String,
    pub text: TextData,
    /// The anchor (start of the first baseline) in document pixels.
    pub anchor: (f32, f32),
}

struct Reader<'a> {
    b: &'a [u8],
    p: usize,
    psb: bool,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.p..self.p.checked_add(n)?)?;
        self.p += n;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes(self.take(2)?.try_into().ok()?))
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }
    fn i32(&mut self) -> Option<i32> {
        Some(self.u32()? as i32)
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_be_bytes(self.take(8)?.try_into().ok()?))
    }
    fn f64(&mut self) -> Option<f64> {
        Some(f64::from_bits(self.u64()?))
    }
    /// A section length: 8 bytes in PSB files, 4 in PSD.
    fn len(&mut self) -> Option<usize> {
        if self.psb { self.u64().map(|v| v as usize) } else { self.u32().map(|v| v as usize) }
    }
    fn key(&mut self) -> Option<&'a [u8]> {
        self.take(4)
    }
    fn unicode(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        let raw = self.take(n.checked_mul(2)?)?;
        let units: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
        Some(String::from_utf16_lossy(&units).trim_end_matches('\0').to_owned())
    }
    /// A class or key id: a 4-byte code when the length is 0.
    fn id(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        let s = self.take(if n == 0 { 4 } else { n })?;
        Some(String::from_utf8_lossy(s).into_owned())
    }
}

/// Values of an Action descriptor that matter here.
#[derive(Debug)]
enum Value {
    Text(String),
    Raw(Vec<u8>),
    Other,
}

fn descriptor(r: &mut Reader, out: &mut Vec<(String, Value)>, depth: u32) -> Option<()> {
    if depth > 16 {
        return None;
    }
    r.unicode()?;
    r.id()?;
    let n = r.u32()?;
    for _ in 0..n {
        let key = r.id()?;
        let v = value(r, out, depth)?;
        out.push((key, v));
    }
    Some(())
}

fn value(r: &mut Reader, out: &mut Vec<(String, Value)>, depth: u32) -> Option<Value> {
    let ty = r.key()?;
    Some(match ty {
        b"TEXT" => Value::Text(r.unicode()?),
        b"tdta" => {
            let n = r.u32()? as usize;
            Value::Raw(r.take(n)?.to_vec())
        }
        b"doub" => {
            r.f64()?;
            Value::Other
        }
        b"UntF" => {
            r.key()?;
            r.f64()?;
            Value::Other
        }
        b"long" => {
            r.i32()?;
            Value::Other
        }
        b"comp" => {
            r.u64()?;
            Value::Other
        }
        b"bool" => {
            r.u8()?;
            Value::Other
        }
        b"enum" => {
            r.id()?;
            r.id()?;
            Value::Other
        }
        b"type" | b"GlbC" => {
            r.unicode()?;
            r.id()?;
            Value::Other
        }
        b"Objc" | b"GlbO" => {
            descriptor(r, out, depth + 1)?;
            Value::Other
        }
        b"VlLs" => {
            let n = r.u32()?;
            for _ in 0..n {
                value(r, out, depth + 1)?;
            }
            Value::Other
        }
        b"alis" | b"Pth " => {
            let n = r.u32()? as usize;
            r.take(n)?;
            Value::Other
        }
        b"UnFl" => {
            r.key()?;
            let n = r.u32()? as usize;
            r.take(n * 8)?;
            Value::Other
        }
        b"obj " => {
            let n = r.u32()?;
            for _ in 0..n {
                match r.key()? {
                    b"prop" => {
                        r.unicode()?;
                        r.id()?;
                        r.id()?;
                    }
                    b"Clss" => {
                        r.unicode()?;
                        r.id()?;
                    }
                    b"Enmr" => {
                        r.unicode()?;
                        r.id()?;
                        r.id()?;
                        r.id()?;
                    }
                    b"rele" => {
                        r.unicode()?;
                        r.id()?;
                        r.u32()?;
                    }
                    b"Idnt" | b"indx" => {
                        r.u32()?;
                    }
                    b"name" => {
                        r.unicode()?;
                        r.id()?;
                        r.unicode()?;
                    }
                    _ => return None,
                }
            }
            Value::Other
        }
        _ => return None,
    })
}

/// Reads the text layers of a PSD/PSB file. Unknown or damaged parts are skipped.
pub fn read(bytes: &[u8]) -> Vec<PsdText> {
    read_inner(bytes).unwrap_or_default()
}

fn read_inner(bytes: &[u8]) -> Option<Vec<PsdText>> {
    let mut r = Reader { b: bytes, p: 0, psb: false };
    if r.key()? != b"8BPS" {
        return None;
    }
    r.psb = r.u16()? == 2;
    r.take(6 + 2 + 4 + 4 + 2 + 2)?;
    let n = r.u32()? as usize; // colour mode data
    r.take(n)?;
    let n = r.u32()? as usize; // image resources
    r.take(n)?;
    r.len()?; // layer and mask information
    r.len()?; // layer info
    let count = (r.u16()? as i16).unsigned_abs() as usize;
    let mut out = Vec::new();
    for _ in 0..count {
        let (top, left) = (r.i32()?, r.i32()?);
        r.take(8)?;
        let channels = r.u16()? as usize;
        r.take(channels * if r.psb { 10 } else { 6 })?;
        r.take(12)?; // blend signature, blend key, opacity, clipping, flags, filler
        let extra = r.u32()? as usize;
        let end = r.p + extra;
        let n = r.u32()? as usize; // layer mask
        r.take(n)?;
        let n = r.u32()? as usize; // blending ranges
        r.take(n)?;
        let name_len = r.u8()? as usize;
        let mut name = String::from_utf8_lossy(r.take(name_len)?).into_owned();
        r.take((4 - (name_len + 1) % 4) % 4)?;
        let mut text = None;
        while r.p + 12 <= end {
            let sig = r.key()?;
            if sig != b"8BIM" && sig != b"8B64" {
                break;
            }
            let key = r.key()?;
            let long = r.psb && matches!(key, b"LMsk" | b"Lr16" | b"Lr32" | b"Layr" | b"Mt16" | b"Mt32" | b"Mtrn" | b"Alph" | b"FMsk" | b"lnk2" | b"FEid" | b"FXid" | b"PxSD");
            let len = if long { r.u64()? as usize } else { r.u32()? as usize };
            let block = r.take(len)?;
            match key {
                b"luni" => {
                    let mut br = Reader { b: block, p: 0, psb: false };
                    if let Some(n) = br.unicode() {
                        name = n;
                    }
                }
                b"TySh" => text = type_tool(block),
                _ => {}
            }
        }
        r.p = end;
        if let Some((mut t, anchor)) = text {
            t.offset = ((anchor.0 - left as f32).round() as i32, (anchor.1 - top as f32).round() as i32);
            out.push(PsdText { name, text: t, anchor });
        }
    }
    Some(out)
}

/// The `TySh` block: transform, then a descriptor with the text and the engine data.
fn type_tool(block: &[u8]) -> Option<(TextData, (f32, f32))> {
    let mut r = Reader { b: block, p: 0, psb: false };
    r.u16()?;
    let (xx, xy, yx, yy, tx, ty) = (r.f64()?, r.f64()?, r.f64()?, r.f64()?, r.f64()?, r.f64()?);
    r.u16()?;
    r.u32()?;
    let mut items = Vec::new();
    descriptor(&mut r, &mut items, 0)?;
    let content = items.iter().find_map(|(k, v)| match (k.as_str(), v) {
        ("Txt ", Value::Text(s)) => Some(s.clone()),
        _ => None,
    })?;
    let engine = items.iter().find_map(|(k, v)| match (k.as_str(), v) {
        ("EngineData", Value::Raw(b)) => Some(b.as_slice()),
        _ => None,
    });
    // The size in the engine data is before the layer's transform (usually a uniform scale).
    let scale = ((xx * yy - xy * yx).abs().sqrt() as f32).max(1e-3);
    let mut t = TextData { content: content.replace("\r\n", "\n").replace('\r', "\n").trim_end_matches('\n').to_owned(), ..Default::default() };
    if let Some(e) = engine {
        engine_data(e, &mut t, scale);
    }
    Some((t, (tx as f32, ty as f32)))
}

/// Pulls the first style run out of the engine data (a PostScript-like text).
fn engine_data(e: &[u8], t: &mut TextData, scale: f32) {
    let text = String::from_utf8_lossy(e);
    let after = |from: usize, key: &str| text[from..].find(key).map(|i| from + i + key.len());
    let number = |at: usize| -> Option<f32> {
        let s = text[at..].trim_start();
        let end = s.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).unwrap_or(s.len());
        s[..end].parse().ok()
    };
    let run = after(0, "/StyleRun").unwrap_or(0);
    if let Some(i) = after(run, "/FontSize ").and_then(number) {
        t.size = i * scale;
    }
    let font_index = after(run, "/Font ").and_then(number).unwrap_or(0.0) as usize;
    if let Some(i) = after(run, "/FillColor")
        && let Some(v) = after(i, "/Values [")
    {
        let nums: Vec<f32> = text[v..].split(']').next().unwrap_or("").split_whitespace().filter_map(|s| s.parse().ok()).collect();
        if nums.len() >= 4 {
            let c = |f: f32| (f.clamp(0.0, 1.0) * 255.0).round() as u8;
            t.color = [c(nums[1]), c(nums[2]), c(nums[3]), c(nums[0])];
        }
    }
    if let Some(i) = after(run, "/Tracking ").and_then(number) {
        // Thousandths of an em.
        t.tracking = i / 1000.0 * t.size;
    }
    if let Some(i) = after(run, "/Leading ").and_then(number)
        && t.size > 0.0
        && text[run..].contains("/AutoLeading false")
    {
        t.line_height = i * scale / t.size;
    }
    if let Some(i) = after(0, "/Justification ").and_then(number) {
        t.align = match i as i32 {
            1 => TextAlign::Right,
            2 => TextAlign::Center,
            _ => TextAlign::Left,
        };
    }
    // Font names: /FontSet [ << /Name (þÿ…UTF-16…) … >> … ]
    if let Some(set) = after(0, "/FontSet") {
        let mut names = Vec::new();
        let mut at = set;
        while let Some(i) = after(at, "/Name (") {
            let raw = &e[i..];
            let (s, used) = ps_string(raw);
            names.push(s);
            at = i + used;
            if names.len() > font_index + 8 {
                break;
            }
        }
        if let Some(n) = names.get(font_index).filter(|n| !n.is_empty()) {
            t.font = n.clone();
        }
    }
    if t.font.ends_with("Bold") || t.font.contains("-Bold") {
        t.weight = 700;
    }
}

/// A PostScript `( … )` string (UTF-16BE with a BOM, backslash escapes) up to the closing paren.
/// Returns the text and the number of bytes read.
fn ps_string(raw: &[u8]) -> (String, usize) {
    let mut bytes = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        match raw[i] {
            b'\\' if i + 1 < raw.len() => {
                bytes.push(raw[i + 1]);
                i += 2;
            }
            b')' => {
                i += 1;
                break;
            }
            b => {
                bytes.push(b);
                i += 1;
            }
        }
    }
    let s = if bytes.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes[2..].as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };
    (s.trim_end_matches('\0').to_owned(), i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_data_gives_font_size_and_colour() {
        let mut name = vec![0xFEu8, 0xFF];
        for u in "Arial-BoldMT".encode_utf16() {
            name.extend_from_slice(&u.to_be_bytes());
        }
        let mut e = b"<< /EngineDict << /StyleRun << /RunArray [ << /StyleSheet << /StyleSheetData << /Font 0 /FontSize 24.0 /FillColor << /Type 1 /Values [ 1.0 1.0 0.0 0.0 ] >> >> >> >> ] >> /ParagraphRun << /Justification 2 >> >> /ResourceDict << /FontSet [ << /Name (".to_vec();
        e.extend_from_slice(&name);
        e.extend_from_slice(b") /Script 0 >> ] >> >>");
        let mut t = TextData::default();
        engine_data(&e, &mut t, 2.0);
        assert_eq!(t.size, 48.0);
        assert_eq!(t.color, [255, 0, 0, 255]);
        assert_eq!(t.font, "Arial-BoldMT");
        assert_eq!(t.weight, 700);
        assert_eq!(t.align, TextAlign::Center);
    }

    #[test]
    fn not_a_psd_gives_nothing() {
        assert!(read(b"hello").is_empty());
    }
}

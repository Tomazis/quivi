use serde_json::{json, Value};
use std::{fmt::Write, fs::File, io::BufReader, path::Path};

#[derive(Default)]
pub struct Meta {
    pub dimensions: String,
    pub summary: String,
    pub raw: String,
    pub nodes: String,
    pub workflow: String,
    pub pos: String,
    pub neg: String,
}
fn decode(b: &[u8]) -> String {
    if let Some(b) = b.strip_prefix(b"UNICODE\0") {
        if b.contains(&0) {
            let big = b.starts_with(&[254, 255]) || b.first() == Some(&0);
            return String::from_utf16_lossy(
                &b.chunks_exact(2)
                    .map(|p| {
                        if big {
                            u16::from_be_bytes([p[0], p[1]])
                        } else {
                            u16::from_le_bytes([p[0], p[1]])
                        }
                    })
                    .collect::<Vec<_>>(),
            )
            .trim_matches(['\u{feff}', '\0'])
            .into();
        }
        return String::from_utf8_lossy(b).into();
    }
    String::from_utf8_lossy(b.strip_prefix(b"ASCII\0\0\0").unwrap_or(b))
        .trim_matches('\0')
        .into()
}
fn trace(g: &Value, v: &Value, seen: &mut Vec<String>) -> String {
    if let Some(s) = v.as_str() {
        return s.into();
    }
    let Some(id) = v[0].as_str() else {
        return String::new();
    };
    if seen.iter().any(|x| x == id) {
        return String::new();
    }
    seen.push(id.into());
    let i = &g[id]["inputs"];
    [
        "text",
        "text_g",
        "text_l",
        "string",
        "value",
        "conditioning",
        "conditioning_1",
        "conditioning_2",
        "positive",
        "negative",
        "text1",
        "text2",
    ]
    .iter()
    .map(|k| trace(g, &i[*k], seen))
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join("\n")
}
pub fn read(p: &Path) -> Meta {
    let mut m = Meta::default();
    if let Ok((w, h)) = crate::images::dimensions(p) {
        m.dimensions = format!(
            "{w} × {h}   ·   {:.1} KiB",
            p.metadata().map_or(0., |f| f.len() as f64 / 1024.)
        );
    }
    let mut raw = json!({});
    let mut add = |k: &str, s: String| {
        let mut key = k.to_owned();
        let mut text = s.trim_matches('\0').trim();
        for prefix in ["workflow", "prompt", "parameters"] {
            if let Some(t) = text.strip_prefix(&format!("{prefix}:")) {
                key = prefix.into();
                text = t.trim()
            }
        }
        if text.contains("Steps:") && !text.starts_with('{') {
            key = "parameters".into()
        }
        let mut unique = key.clone();
        let mut n = 1;
        while raw.get(&unique).is_some() {
            n += 1;
            unique = format!("{key} {n}")
        }
        raw[unique] = serde_json::from_str(text).unwrap_or_else(|_| json!(text));
    };
    if let Ok(f) = File::open(p) {
        if let Ok(r) = png::Decoder::new(BufReader::new(f)).read_info() {
            let i = r.info();
            for t in &i.uncompressed_latin1_text {
                add(&t.keyword, t.text.clone())
            }
            for t in &i.compressed_latin1_text {
                if let Ok(s) = t.get_text() {
                    add(&t.keyword, s)
                }
            }
            for t in &i.utf8_text {
                if let Ok(s) = t.get_text() {
                    add(&t.keyword, s)
                }
            }
        }
    }
    if let Ok(f) = File::open(p) {
        if let Ok(e) = exif::Reader::new().read_from_container(&mut BufReader::new(f)) {
            for t in e.fields() {
                let s = match &t.value {
                    exif::Value::Byte(b) | exif::Value::Undefined(b, _)
                        if t.tag == exif::Tag::UserComment =>
                    {
                        decode(b)
                    }
                    exif::Value::Ascii(a) if !a.is_empty() => decode(&a[0]),
                    _ => t.display_value().to_string(),
                };
                add(&t.tag.to_string(), s)
            }
        }
    }
    use image::ImageDecoder;
    if let Ok(reader) = image::ImageReader::open(p) {
        if let Ok(mut decoder) = reader.into_decoder() {
            if let Ok(Some(xmp)) = decoder.xmp_metadata() {
                add("XMP", decode(&xmp))
            }
        }
    }
    m.raw = format!("{raw:#}");
    if let Some(s) = raw["parameters"].as_str() {
        let (a, b) = s.rsplit_once("Steps:").unwrap_or((s, ""));
        let (pos, neg) = a.split_once("Negative prompt:").unwrap_or((a, ""));
        m.pos = pos.trim().into();
        m.neg = neg.trim().into();
        m.summary = format!("A1111 / Forge\nSteps: {}", b.replace(", ", "\n"));
    }
    let w = &raw["workflow"];
    if !w.is_null() {
        m.workflow = format!("{w:#}")
    }
    let g = &raw["prompt"];
    if let Some(nodes) = g.as_object() {
        for (id, node) in nodes {
            let class = node["class_type"].as_str().unwrap_or("");
            let mode = w["nodes"]
                .as_array()
                .and_then(|a| a.iter().find(|x| x["id"].to_string() == *id))
                .and_then(|x| x["mode"].as_i64())
                .unwrap_or(0);
            let state = match mode {
                2 => "mute",
                4 => "bypass",
                _ => "",
            };
            let _ = writeln!(m.nodes, "#{id} {class} {state}\n{node:#}\n");
            if mode == 2 || mode == 4 {
                continue;
            }
            let i = &node["inputs"];
            for (key, out) in [("positive", &mut m.pos), ("negative", &mut m.neg)] {
                let input = if key == "positive" && class == "BasicGuider" {
                    "conditioning"
                } else {
                    key
                };
                let text = trace(g, &i[input], &mut vec![]);
                if !text.is_empty() && !out.contains(&text) {
                    if !out.is_empty() {
                        out.push('\n')
                    }
                    out.push_str(&text)
                }
            }
            if let Some(inputs) = i.as_object() {
                let mut fields = String::new();
                for (k, v) in inputs {
                    if !v.is_array() && k != "text" {
                        let _ = writeln!(fields, "{k} = {v}");
                    }
                }
                if !fields.is_empty() {
                    let _ = writeln!(m.summary, "\n#{id} {class}\n{fields}");
                }
            }
        }
    } else if !w.is_null() {
        m.nodes = format!("{:#}", w["nodes"])
    }
    if m.summary.is_empty() {
        m.summary = "No generation settings found. Check Raw data for other metadata.".into()
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn comment() {
        assert_eq!(decode(b"UNICODE\0\0a\0b"), "ab");
        assert_eq!(decode(b"ASCII\0\0\0abc"), "abc");
    }
    #[test]
    fn graph() {
        let g = json!({"1":{"inputs":{"text":"sky"}},"2":{"inputs":{"conditioning_1":["1",0],"conditioning_2":["2",0]}}});
        assert_eq!(trace(&g, &json!(["2", 0]), &mut vec![]), "sky");
    }
    #[test]
    fn samples() {
        let Some(dir) = std::env::var_os("META_SAMPLES") else {
            return;
        };
        for (file, expected) in [
            ("a1111.jpg", "Seed: 42"),
            ("a1111.png", "Seed: 12345"),
            ("comfy.webp", "style.safetensors"),
            ("comfy_custom.png", "flux.safetensors"),
            ("comfy_synth.png", "style.safetensors"),
        ] {
            let m = read(&Path::new(&dir).join(file));
            assert!(m.summary.contains(expected), "{file} {}", m.summary);
            assert!(!m.pos.is_empty(), "{file}");
        }
    }
}

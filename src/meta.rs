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
fn decode(bytes: &[u8]) -> String {
    if let Some(bytes) = bytes.strip_prefix(b"UNICODE\0") {
        if bytes.contains(&0) {
            let big = bytes.starts_with(&[254, 255]) || bytes.first() == Some(&0);
            return String::from_utf16_lossy(
                &bytes
                    .chunks_exact(2)
                    .map(|pair| {
                        if big {
                            u16::from_be_bytes([pair[0], pair[1]])
                        } else {
                            u16::from_le_bytes([pair[0], pair[1]])
                        }
                    })
                    .collect::<Vec<_>>(),
            )
            .trim_matches(['\u{feff}', '\0'])
            .into();
        }
        return String::from_utf8_lossy(bytes).into();
    }
    String::from_utf8_lossy(bytes.strip_prefix(b"ASCII\0\0\0").unwrap_or(bytes))
        .trim_matches('\0')
        .into()
}
fn trace(graph: &Value, value: &Value, seen: &mut Vec<String>) -> String {
    if let Some(text) = value.as_str() {
        return text.into();
    }
    let Some(id) = value[0].as_str() else {
        return String::new();
    };
    if seen.iter().any(|visited_id| visited_id == id) {
        return String::new();
    }
    seen.push(id.into());
    let inputs = &graph[id]["inputs"];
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
    .map(|key| trace(graph, &inputs[*key], seen))
    .filter(|text| !text.is_empty())
    .collect::<Vec<_>>()
    .join("\n")
}
pub fn read(path: &Path) -> Meta {
    let mut metadata = Meta::default();
    if let Ok((width, height)) = crate::images::dimensions(path) {
        metadata.dimensions = format!(
            "{width} × {height}   ·   {:.1} KiB",
            path.metadata()
                .map_or(0., |file_info| file_info.len() as f64 / 1024.)
        );
    }
    let mut raw = json!({});
    let mut add = |key: &str, text: String| {
        let mut key = key.to_owned();
        let mut text = text.trim_matches('\0').trim();
        for prefix in ["workflow", "prompt", "parameters"] {
            if let Some(field) = text.strip_prefix(&format!("{prefix}:")) {
                key = prefix.into();
                text = field.trim()
            }
        }
        if text.contains("Steps:") && !text.starts_with('{') {
            key = "parameters".into()
        }
        let mut unique = key.clone();
        let mut suffix = 1;
        while raw.get(&unique).is_some() {
            suffix += 1;
            unique = format!("{key} {suffix}")
        }
        raw[unique] = serde_json::from_str(text).unwrap_or_else(|_| json!(text));
    };
    if let Ok(file) = File::open(path) {
        if let Ok(reader) = png::Decoder::new(BufReader::new(file)).read_info() {
            let info = reader.info();
            for field in &info.uncompressed_latin1_text {
                add(&field.keyword, field.text.clone())
            }
            for field in &info.compressed_latin1_text {
                if let Ok(text) = field.get_text() {
                    add(&field.keyword, text)
                }
            }
            for field in &info.utf8_text {
                if let Ok(text) = field.get_text() {
                    add(&field.keyword, text)
                }
            }
        }
    }
    if let Ok(file) = File::open(path) {
        if let Ok(exif) = exif::Reader::new().read_from_container(&mut BufReader::new(file)) {
            for field in exif.fields() {
                let text = match &field.value {
                    exif::Value::Byte(bytes) | exif::Value::Undefined(bytes, _)
                        if field.tag == exif::Tag::UserComment =>
                    {
                        decode(bytes)
                    }
                    exif::Value::Ascii(ascii) if !ascii.is_empty() => decode(&ascii[0]),
                    _ => field.display_value().to_string(),
                };
                add(&field.tag.to_string(), text)
            }
        }
    }
    use image::ImageDecoder;
    if let Ok(reader) = image::ImageReader::open(path) {
        if let Ok(mut decoder) = reader.into_decoder() {
            if let Ok(Some(xmp)) = decoder.xmp_metadata() {
                add("XMP", decode(&xmp))
            }
        }
    }
    metadata.raw = format!("{raw:#}");
    if let Some(text) = raw["parameters"].as_str() {
        let (prompt, settings) = text.rsplit_once("Steps:").unwrap_or((text, ""));
        let (pos, neg) = prompt
            .split_once("Negative prompt:")
            .unwrap_or((prompt, ""));
        metadata.pos = pos.trim().into();
        metadata.neg = neg.trim().into();
        metadata.summary = format!("A1111 / Forge\nSteps: {}", settings.replace(", ", "\n"));
    }
    let workflow = &raw["workflow"];
    if !workflow.is_null() {
        metadata.workflow = format!("{workflow:#}")
    }
    let graph = &raw["prompt"];
    if let Some(nodes) = graph.as_object() {
        for (id, node) in nodes {
            let class = node["class_type"].as_str().unwrap_or("");
            let mode = workflow["nodes"]
                .as_array()
                .and_then(|nodes| nodes.iter().find(|node| node["id"].to_string() == *id))
                .and_then(|node| node["mode"].as_i64())
                .unwrap_or(0);
            let state = match mode {
                2 => "mute",
                4 => "bypass",
                _ => "",
            };
            let _ = writeln!(metadata.nodes, "#{id} {class} {state}\n{node:#}\n");
            if mode == 2 || mode == 4 {
                continue;
            }
            let inputs = &node["inputs"];
            for (key, out) in [
                ("positive", &mut metadata.pos),
                ("negative", &mut metadata.neg),
            ] {
                let input = if key == "positive" && class == "BasicGuider" {
                    "conditioning"
                } else {
                    key
                };
                let text = trace(graph, &inputs[input], &mut vec![]);
                if !text.is_empty() && !out.contains(&text) {
                    if !out.is_empty() {
                        out.push('\n')
                    }
                    out.push_str(&text)
                }
            }
            if let Some(inputs) = inputs.as_object() {
                let mut fields = String::new();
                for (key, value) in inputs {
                    if !value.is_array() && key != "text" {
                        let _ = writeln!(fields, "{key} = {value}");
                    }
                }
                if !fields.is_empty() {
                    let _ = writeln!(metadata.summary, "\n#{id} {class}\n{fields}");
                }
            }
        }
    } else if !workflow.is_null() {
        metadata.nodes = format!("{:#}", workflow["nodes"])
    }
    if metadata.summary.is_empty() {
        metadata.summary = "No generation settings found. Check Raw data for other metadata.".into()
    }
    metadata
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
        let graph = json!({"1":{"inputs":{"text":"sky"}},"2":{"inputs":{"conditioning_1":["1",0],"conditioning_2":["2",0]}}});
        assert_eq!(trace(&graph, &json!(["2", 0]), &mut vec![]), "sky");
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
            let metadata = read(&Path::new(&dir).join(file));
            assert!(
                metadata.summary.contains(expected),
                "{file} {}",
                metadata.summary
            );
            assert!(!metadata.pos.is_empty(), "{file}");
        }
    }
}

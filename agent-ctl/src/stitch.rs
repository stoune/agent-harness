use regex_lite::Regex;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct ExtractedAsset {
    pub kind: &'static str,
    pub source_rel: String,
    pub suggested_name: String,
    pub bytes: Vec<u8>,
}

pub fn cmd_validate_svg(target: &Path) -> i32 {
    let mut files = Vec::new();
    if target.is_file() {
        files.push(target.to_path_buf());
    } else if target.is_dir() {
        collect_files_recursive(target, &mut files);
        files.retain(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
        });
    } else {
        eprintln!("ERROR: path does not exist: {}", target.display());
        return 1;
    }

    if files.is_empty() {
        eprintln!("ERROR: no .svg files found under {}", target.display());
        return 1;
    }

    let mut errors = Vec::new();
    for path in &files {
        match fs::read_to_string(path) {
            Ok(content) => {
                if let Err(reason) = validate_svg_markup(&content) {
                    errors.push(format!("{}: {reason}", path.display()));
                }
            }
            Err(e) => errors.push(format!("{}: failed to read file: {e}", path.display())),
        }
    }

    if !errors.is_empty() {
        for err in errors {
            eprintln!("SVG INVALID: {err}");
        }
        return 1;
    }

    println!(
        "Validated {} SVG file(s): all clean (viewBox present, zero <text> nodes).",
        files.len()
    );
    0
}

pub fn validate_svg_markup(svg: &str) -> Result<(), String> {
    let trimmed = svg.trim();
    let svg_open = Regex::new(r"(?is)<svg\b[^>]*>").expect("valid regex");
    let svg_close = Regex::new(r"(?is)</svg\s*>").expect("valid regex");
    let viewbox_re = Regex::new(r#"(?i)\bviewBox\s*=\s*["'][^"']+["']"#).expect("valid regex");
    let text_node_re = Regex::new(r"(?is)<\s*text\b").expect("valid regex");

    let Some(open_match) = svg_open.find(trimmed) else {
        return Err("missing opening <svg> tag".to_string());
    };
    if !svg_close.is_match(trimmed) {
        return Err("missing closing </svg> tag".to_string());
    }
    if !viewbox_re.is_match(open_match.as_str()) {
        return Err("missing `viewBox` attribute on root <svg>".to_string());
    }
    if text_node_re.is_match(trimmed) {
        return Err(
            "contains font-dependent `<text>` element; convert glyphs to vector paths".to_string(),
        );
    }
    if trimmed.contains("<!-- placeholder -->") {
        return Err("contains Stitch placeholder stub comment".to_string());
    }
    Ok(())
}

pub fn cmd_extract(input_dir: &Path, out_dir: Option<&Path>) -> i32 {
    if !input_dir.is_dir() {
        eprintln!(
            "ERROR: Stitch input must be an extracted directory (extract .zip to a temp folder first): {}",
            input_dir.display()
        );
        return 1;
    }

    let assets = match scan_stitch_directory(input_dir) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("ERROR: {e}");
            return 1;
        }
    };

    if assets.is_empty() {
        println!("No Stitch assets found in {}.", input_dir.display());
        return 0;
    }

    if let Some(dest) = out_dir {
        if let Err(e) = fs::create_dir_all(dest) {
            eprintln!("ERROR: failed to create {}: {e}", dest.display());
            return 1;
        }
        let mut used_names = BTreeSet::new();
        for asset in &assets {
            let final_name = deduplicate_name(&asset.suggested_name, &mut used_names);
            let out_path = dest.join(&final_name);
            if let Err(e) = fs::write(&out_path, &asset.bytes) {
                eprintln!("ERROR: failed to write {}: {e}", out_path.display());
                return 1;
            }
            println!(
                "[{}] {} -> {}",
                asset.kind,
                asset.source_rel,
                out_path.display()
            );
        }
    } else {
        for asset in &assets {
            println!(
                "[{}] {} -> {} ({} B)",
                asset.kind,
                asset.source_rel,
                asset.suggested_name,
                asset.bytes.len()
            );
        }
    }
    0
}

pub fn scan_stitch_directory(root: &Path) -> Result<Vec<ExtractedAsset>, String> {
    let mut files = Vec::new();
    collect_files_recursive(root, &mut files);
    files.sort();

    let fenced_svg_re =
        Regex::new(r"(?is)```(?:svg|xml)\s*(<svg\b.*?</svg\s*>)\s*```").expect("valid regex");
    let inline_svg_re = Regex::new(r"(?is)<svg\b[^>]*>.*?</svg\s*>").expect("valid regex");
    let b64_svg_re =
        Regex::new(r"(?i)data:image/svg\+xml;base64,([A-Za-z0-9+/=]+)").expect("valid regex");

    let mut out = Vec::new();

    for file in files {
        let rel = file
            .strip_prefix(root)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        let ext = file
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let file_name = file.file_name().and_then(|n| n.to_str()).unwrap_or("asset");

        if ext == "svg" {
            let bytes = fs::read(&file).map_err(|e| format!("read {}: {e}", file.display()))?;
            out.push(ExtractedAsset {
                kind: "svg-file",
                source_rel: rel,
                suggested_name: sanitize_name(file_name),
                bytes,
            });
            continue;
        }

        if file_name.eq_ignore_ascii_case("screen.png") {
            let bytes = fs::read(&file).map_err(|e| format!("read {}: {e}", file.display()))?;
            let parent_label = file
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("screen");
            let clean_parent = parent_label.trim_end_matches(".svg");
            out.push(ExtractedAsset {
                kind: "screen-png",
                source_rel: rel,
                suggested_name: sanitize_name(&format!("{clean_parent}-screen.png")),
                bytes,
            });
            continue;
        }

        if ext == "md" {
            if let Ok(text) = fs::read_to_string(&file) {
                let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("doc");
                for (idx, caps) in fenced_svg_re.captures_iter(&text).enumerate() {
                    if let Some(m) = caps.get(1) {
                        let svg = m.as_str();
                        if !is_placeholder_svg(svg) {
                            out.push(ExtractedAsset {
                                kind: "md-fenced-svg",
                                source_rel: rel.clone(),
                                suggested_name: sanitize_name(&format!("{stem}-{}.svg", idx + 1)),
                                bytes: svg.as_bytes().to_vec(),
                            });
                        }
                    }
                }
            }
            continue;
        }

        if ext == "html" || ext == "htm" {
            if let Ok(text) = fs::read_to_string(&file) {
                let parent_label = file
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .unwrap_or("html")
                    .trim_end_matches(".svg");

                for (idx, caps) in b64_svg_re.captures_iter(&text).enumerate() {
                    if let Some(b64) = caps.get(1) {
                        if let Some(decoded) = decode_base64(b64.as_str()) {
                            if let Ok(svg_str) = std::str::from_utf8(&decoded) {
                                if svg_str.contains("<svg") && !is_placeholder_svg(svg_str) {
                                    out.push(ExtractedAsset {
                                        kind: "html-base64-svg",
                                        source_rel: rel.clone(),
                                        suggested_name: sanitize_name(&format!(
                                            "{parent_label}-b64-{}.svg",
                                            idx + 1
                                        )),
                                        bytes: decoded,
                                    });
                                }
                            }
                        }
                    }
                }

                for (idx, m) in inline_svg_re.find_iter(&text).enumerate() {
                    let svg = unescape_js_svg(m.as_str());
                    if !is_placeholder_svg(&svg) {
                        out.push(ExtractedAsset {
                            kind: "html-inline-svg",
                            source_rel: rel.clone(),
                            suggested_name: sanitize_name(&format!(
                                "{parent_label}-inline-{}.svg",
                                idx + 1
                            )),
                            bytes: svg.into_bytes(),
                        });
                    }
                }
            }
        }
    }

    Ok(out)
}

fn is_placeholder_svg(svg: &str) -> bool {
    let lower = svg.to_ascii_lowercase();
    lower.contains("<!-- placeholder") || lower.len() < 32
}

fn unescape_js_svg(raw: &str) -> String {
    raw.replace("\\\"", "\"")
        .replace("\\n", "\n")
        .replace("\\/", "/")
}

fn sanitize_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect()
}

fn deduplicate_name(base: &str, used: &mut BTreeSet<String>) -> String {
    if used.insert(base.to_string()) {
        return base.to_string();
    }
    let (stem, ext) = match base.rsplit_once('.') {
        Some((s, e)) => (s, format!(".{e}")),
        None => (base, String::new()),
    };
    for idx in 2..10_000 {
        let candidate = format!("{stem}-{idx}{ext}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    base.to_string()
}

fn collect_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_files_recursive(&path, out);
        } else if meta.is_file() {
            out.push(path);
        }
    }
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.is_empty() || clean.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for chunk in clean.chunks_exact(4) {
        let a = b64_val(chunk[0])?;
        let b = b64_val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = b64_val(chunk[2])?;
            out.push(((b & 0x0f) << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = b64_val(chunk[3])?;
                out.push(((c & 0x03) << 6) | d);
            }
        }
    }
    Some(out)
}

fn b64_val(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

pub fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = if chunk.len() > 1 { chunk[1] } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] } else { 0 };

        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub fn cmd_ui_bench(
    repo_root: &Path,
    reference: &Path,
    candidate: &Path,
    output: &Path,
    title: &str,
) -> i32 {
    let template_path = repo_root
        .join("docs")
        .join("ui-bench")
        .join("onion-skin-template.html");
    let Ok(template_html) = fs::read_to_string(&template_path) else {
        eprintln!(
            "ERROR: UI bench template not found at {}",
            template_path.display()
        );
        return 1;
    };
    let ref_uri = match image_to_data_uri(reference) {
        Ok(u) => u,
        Err(e) => {
            eprintln!("ERROR: {e}");
            return 1;
        }
    };
    let cand_uri = match image_to_data_uri(candidate) {
        Ok(u) => u,
        Err(e) => {
            eprintln!("ERROR: {e}");
            return 1;
        }
    };

    let title_html = html_escape(title);
    let title_json = serde_json::to_string(title).unwrap_or_else(|_| "\"UI Review\"".to_string());
    let ref_json = serde_json::to_string(&ref_uri).unwrap_or_else(|_| "\"\"".to_string());
    let cand_json = serde_json::to_string(&cand_uri).unwrap_or_else(|_| "\"\"".to_string());

    let rendered = template_html
        .replace("/*__BENCH_TITLE__*/", &title_html)
        .replace(
            "/*__BENCH_TITLE_JSON__*/ \"Interactive Comparison\"",
            &title_json,
        )
        .replace("/*__REF_DATA_URI__*/ \"\"", &ref_json)
        .replace("/*__CAND_DATA_URI__*/ \"\"", &cand_json)
        .replace("\r\n", "\n");

    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(e) = fs::create_dir_all(parent) {
                eprintln!("ERROR: failed to create {}: {e}", parent.display());
                return 1;
            }
        }
    }
    if let Err(e) = fs::write(output, rendered.as_bytes()) {
        eprintln!("ERROR: failed to write {}: {e}", output.display());
        return 1;
    }
    println!("Generated UI acceptance bench: {}", output.display());
    0
}

fn image_to_data_uri(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    };
    Ok(format!("data:{mime};base64,{}", encode_base64(&bytes)))
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_clean_svg_and_rejects_text_or_missing_viewbox() {
        let ok_svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M0 0h24v24H0z"/></svg>"#;
        assert!(validate_svg_markup(ok_svg).is_ok());

        let no_vb = r#"<svg xmlns="http://www.w3.org/2000/svg"><path d="M0 0h24v24H0z"/></svg>"#;
        assert!(validate_svg_markup(no_vb).is_err());

        let has_text = r#"<svg viewBox="0 0 24 24"><text x="0" y="12">Hi</text></svg>"#;
        assert!(validate_svg_markup(has_text).is_err());
    }
}

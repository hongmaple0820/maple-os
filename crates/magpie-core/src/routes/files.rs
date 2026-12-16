use std::fs;
use std::path::{Component, Path, PathBuf};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::server::{now_ms, AppState};

const MAX_TEXT_PREVIEW_BYTES: usize = 512 * 1024;
const MAX_IMAGE_PREVIEW_BYTES: usize = 8 * 1024 * 1024;
const MAX_PDF_PREVIEW_BYTES: usize = 12 * 1024 * 1024;
const MAX_MEDIA_PREVIEW_BYTES: usize = 16 * 1024 * 1024;
const MAX_TREE_DEPTH: usize = 5;

const IGNORED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    ".gradle",
    ".dart_tool",
    "dist",
    "build",
    ".next",
    ".venv",
    "__pycache__",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileTreeQuery {
    pub root: String,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilePreviewQuery {
    pub root: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileTreeEntry {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ext: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilePreviewPayload {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub mime_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    pub size_bytes: u64,
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

fn is_sensitive_rel_or_abs(path: &Path) -> bool {
    let normalized = path.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if file_name == ".env"
        || file_name.starts_with(".env.")
        || file_name == "daemon.token"
        || file_name == "id_rsa"
        || file_name == "id_ed25519"
        || file_name.ends_with(".pem")
        || file_name.ends_with(".key")
    {
        return true;
    }
    normalized.contains("/secrets/") || normalized.starts_with("secrets/")
}

fn path_is_within(child: &Path, root: &Path) -> bool {
    let c = child.to_string_lossy();
    let r = root.to_string_lossy();
    #[cfg(windows)]
    {
        let cl = c.to_ascii_lowercase();
        let rl = r.to_ascii_lowercase();
        let r_trim = rl.trim_end_matches(['\\', '/']);
        cl == r_trim || cl.starts_with(&format!("{r_trim}\\")) || cl.starts_with(&format!("{r_trim}/"))
    }
    #[cfg(not(windows))]
    {
        let r_trim = r.trim_end_matches('/');
        c == r_trim || c.starts_with(&format!("{r_trim}/"))
    }
}

fn resolve_contained_file(
    deck_home: &Path,
    raw_root: &str,
    raw_path: &str,
) -> Result<(PathBuf, PathBuf, String), (StatusCode, &'static str, String)> {
    let root_trimmed = raw_root.trim();
    if root_trimmed.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "INVALID_ROOT", "root path is required".to_string()));
    }
    let root_canon = fs::canonicalize(Path::new(root_trimmed)).map_err(|e| {
        (
            StatusCode::NOT_FOUND,
            "ROOT_NOT_FOUND",
            format!("root `{root_trimmed}` unavailable: {e}"),
        )
    })?;
    if !root_canon.is_dir() {
        return Err((
            StatusCode::BAD_REQUEST,
            "ROOT_NOT_DIR",
            format!("root `{root_trimmed}` is not a directory"),
        ));
    }

    let req_trimmed = raw_path.trim();
    if req_trimmed.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "INVALID_PATH", "path is required".to_string()));
    }

    let req_path = Path::new(req_trimmed);
    for comp in req_path.components() {
        if matches!(comp, Component::ParentDir) {
            return Err((
                StatusCode::FORBIDDEN,
                "PATH_TRAVERSAL_DENIED",
                "Path traversal (`..`) is forbidden in file preview".to_string(),
            ));
        }
    }

    let joined = if req_path.is_absolute() {
        req_path.to_path_buf()
    } else {
        root_canon.join(req_path)
    };
    let target_canon = fs::canonicalize(&joined).map_err(|e| {
        (
            StatusCode::NOT_FOUND,
            "FILE_NOT_FOUND",
            format!("file `{req_trimmed}` not found: {e}"),
        )
    })?;

    if !path_is_within(&target_canon, &root_canon) {
        return Err((
            StatusCode::FORBIDDEN,
            "WORKSPACE_BOUNDARY_DENIED",
            "Target file lies outside project root".to_string(),
        ));
    }

    let token_path = deck_home.join("daemon.token");
    let token_canon = fs::canonicalize(&token_path).unwrap_or(token_path);
    if path_is_within(&target_canon, &token_canon) || is_sensitive_rel_or_abs(&target_canon) {
        return Err((
            StatusCode::FORBIDDEN,
            "SENSITIVE_FILE_BLOCKED",
            "Sensitive credential/secret files are blocked from preview".to_string(),
        ));
    }

    if !target_canon.is_file() {
        return Err((
            StatusCode::BAD_REQUEST,
            "NOT_A_FILE",
            "Target path is a directory, not a file".to_string(),
        ));
    }

    let rel = target_canon
        .strip_prefix(&root_canon)
        .unwrap_or(&target_canon)
        .to_string_lossy()
        .replace('\\', "/");
    Ok((root_canon, target_canon, rel))
}

fn walk_files_tree(
    root: &Path,
    dir: &Path,
    depth: usize,
    limit: usize,
    out: &mut Vec<FileTreeEntry>,
) {
    if depth > MAX_TREE_DEPTH || out.len() >= limit {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<(String, PathBuf, bool, u64)> = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let is_dir = meta.is_dir();
        if is_dir && IGNORED_DIRS.iter().any(|d| d.eq_ignore_ascii_case(&name)) {
            continue;
        }
        if !is_dir && is_sensitive_rel_or_abs(&path) {
            continue;
        }
        items.push((name, path, is_dir, if is_dir { 0 } else { meta.len() }));
    }
    items.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase())));

    for (name, path, is_dir, size) in items {
        if out.len() >= limit {
            break;
        }
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let ext = if is_dir {
            None
        } else {
            path.extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
        };
        out.push(FileTreeEntry {
            path: rel,
            name,
            is_dir,
            size,
            ext,
        });
        if is_dir && out.len() < limit {
            walk_files_tree(root, &path, depth + 1, limit, out);
        }
    }
}

fn classify_file_format(ext: &str) -> (&'static str, &'static str, Option<&'static str>) {
    match ext {
        "md" | "markdown" | "mdx" => ("markdown", "text/markdown", Some("markdown")),
        "json" | "jsonc" => ("json", "application/json", Some("json")),
        "rs" => ("code", "text/plain", Some("rust")),
        "ts" | "mts" | "cts" => ("code", "text/plain", Some("typescript")),
        "tsx" => ("code", "text/plain", Some("tsx")),
        "js" | "mjs" | "cjs" => ("code", "text/plain", Some("javascript")),
        "jsx" => ("code", "text/plain", Some("jsx")),
        "py" => ("code", "text/plain", Some("python")),
        "go" => ("code", "text/plain", Some("go")),
        "dart" => ("code", "text/plain", Some("dart")),
        "kt" | "kts" => ("code", "text/plain", Some("kotlin")),
        "swift" => ("code", "text/plain", Some("swift")),
        "java" => ("code", "text/plain", Some("java")),
        "c" | "h" => ("code", "text/plain", Some("c")),
        "cpp" | "cc" | "hpp" => ("code", "text/plain", Some("cpp")),
        "css" | "scss" => ("code", "text/css", Some("css")),
        "html" | "htm" => ("code", "text/html", Some("html")),
        "xml" => ("code", "application/xml", Some("xml")),
        "yaml" | "yml" => ("code", "text/yaml", Some("yaml")),
        "toml" => ("code", "text/plain", Some("toml")),
        "sql" => ("code", "text/plain", Some("sql")),
        "sh" | "bash" | "zsh" | "ps1" | "bat" | "cmd" => ("code", "text/plain", Some("shell")),
        "txt" | "log" | "csv" | "ini" | "cfg" | "conf" | "gitignore" | "editorconfig" => {
            ("text", "text/plain", Some("text"))
        }
        "png" => ("image", "image/png", None),
        "jpg" | "jpeg" => ("image", "image/jpeg", None),
        "gif" => ("image", "image/gif", None),
        "webp" => ("image", "image/webp", None),
        "svg" => ("image", "image/svg+xml", Some("xml")),
        "ico" => ("image", "image/x-icon", None),
        "pdf" => ("pdf", "application/pdf", None),
        "mp3" => ("audio", "audio/mpeg", None),
        "wav" => ("audio", "audio/wav", None),
        "ogg" => ("audio", "audio/ogg", None),
        "m4a" => ("audio", "audio/mp4", None),
        "mp4" => ("video", "video/mp4", None),
        "webm" => ("video", "video/webm", None),
        "docx" => ("binary", "application/vnd.openxmlformats-officedocument.wordprocessingml.document", None),
        "xlsx" => ("binary", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", None),
        "pptx" => ("binary", "application/vnd.openxmlformats-officedocument.presentationml.presentation", None),
        "zip" | "tar" | "gz" | "7z" => ("binary", "application/octet-stream", None),
        _ => ("auto", "application/octet-stream", None),
    }
}

pub fn build_file_preview(
    deck_home: &Path,
    raw_root: &str,
    raw_path: &str,
) -> Result<FilePreviewPayload, (StatusCode, &'static str, String)> {
    let (_root, target, rel) = resolve_contained_file(deck_home, raw_root, raw_path)?;
    let meta = fs::metadata(&target).map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "STAT_FAILED",
            format!("metadata failed: {e}"),
        )
    })?;
    let size_bytes = meta.len();
    let name = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&rel)
        .to_string();
    let ext = target
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let (kind_hint, mime_type, language) = classify_file_format(&ext);

    match kind_hint {
        "image" => {
            if size_bytes as usize > MAX_IMAGE_PREVIEW_BYTES {
                return Ok(FilePreviewPayload {
                    path: rel,
                    name,
                    kind: "binary".to_string(),
                    mime_type: mime_type.to_string(),
                    language: None,
                    size_bytes,
                    truncated: true,
                    line_count: None,
                    content: None,
                    data_url: None,
                    note: Some(format!("Image exceeds {} MB preview limit", MAX_IMAGE_PREVIEW_BYTES / (1024 * 1024))),
                });
            }
            let bytes = fs::read(&target).map_err(|e| {
                (StatusCode::INTERNAL_SERVER_ERROR, "READ_FAILED", e.to_string())
            })?;
            let data_url = format!("data:{mime_type};base64,{}", STANDARD.encode(&bytes));
            Ok(FilePreviewPayload {
                path: rel,
                name,
                kind: "image".to_string(),
                mime_type: mime_type.to_string(),
                language: language.map(str::to_string),
                size_bytes,
                truncated: false,
                line_count: None,
                content: None,
                data_url: Some(data_url),
                note: None,
            })
        }
        "pdf" => {
            if size_bytes as usize > MAX_PDF_PREVIEW_BYTES {
                return Ok(FilePreviewPayload {
                    path: rel,
                    name,
                    kind: "binary".to_string(),
                    mime_type: mime_type.to_string(),
                    language: None,
                    size_bytes,
                    truncated: true,
                    line_count: None,
                    content: None,
                    data_url: None,
                    note: Some(format!("PDF exceeds {} MB inline preview limit", MAX_PDF_PREVIEW_BYTES / (1024 * 1024))),
                });
            }
            let bytes = fs::read(&target).map_err(|e| {
                (StatusCode::INTERNAL_SERVER_ERROR, "READ_FAILED", e.to_string())
            })?;
            let data_url = format!("data:{mime_type};base64,{}", STANDARD.encode(&bytes));
            Ok(FilePreviewPayload {
                path: rel,
                name,
                kind: "pdf".to_string(),
                mime_type: mime_type.to_string(),
                language: None,
                size_bytes,
                truncated: false,
                line_count: None,
                content: None,
                data_url: Some(data_url),
                note: None,
            })
        }
        "audio" | "video" => {
            if size_bytes as usize > MAX_MEDIA_PREVIEW_BYTES {
                return Ok(FilePreviewPayload {
                    path: rel,
                    name,
                    kind: "binary".to_string(),
                    mime_type: mime_type.to_string(),
                    language: None,
                    size_bytes,
                    truncated: true,
                    line_count: None,
                    content: None,
                    data_url: None,
                    note: Some(format!("Media exceeds {} MB inline preview limit", MAX_MEDIA_PREVIEW_BYTES / (1024 * 1024))),
                });
            }
            let bytes = fs::read(&target).map_err(|e| {
                (StatusCode::INTERNAL_SERVER_ERROR, "READ_FAILED", e.to_string())
            })?;
            let data_url = format!("data:{mime_type};base64,{}", STANDARD.encode(&bytes));
            Ok(FilePreviewPayload {
                path: rel,
                name,
                kind: kind_hint.to_string(),
                mime_type: mime_type.to_string(),
                language: None,
                size_bytes,
                truncated: false,
                line_count: None,
                content: None,
                data_url: Some(data_url),
                note: None,
            })
        }
        "binary" => Ok(FilePreviewPayload {
            path: rel,
            name,
            kind: "binary".to_string(),
            mime_type: mime_type.to_string(),
            language: None,
            size_bytes,
            truncated: false,
            line_count: None,
            content: None,
            data_url: None,
            note: Some("Binary / Office archive — inline text rendering skipped honestly.".to_string()),
        }),
        _ => {
            // Read bounded bytes for text/code/markdown/json/auto
            let raw = fs::read(&target).map_err(|e| {
                (StatusCode::INTERNAL_SERVER_ERROR, "READ_FAILED", e.to_string())
            })?;
            let truncated = raw.len() > MAX_TEXT_PREVIEW_BYTES;
            let slice = if truncated {
                &raw[..MAX_TEXT_PREVIEW_BYTES]
            } else {
                &raw[..]
            };
            // Detect NUL bytes in unknown extension -> binary fallback
            if kind_hint == "auto" && slice.contains(&0u8) {
                return Ok(FilePreviewPayload {
                    path: rel,
                    name,
                    kind: "binary".to_string(),
                    mime_type: "application/octet-stream".to_string(),
                    language: None,
                    size_bytes,
                    truncated: false,
                    line_count: None,
                    content: None,
                    data_url: None,
                    note: Some("Binary file detected (contains NUL bytes).".to_string()),
                });
            }
            let text = String::from_utf8_lossy(slice).to_string();
            let line_count = text.lines().count();
            let final_kind = if kind_hint == "auto" { "text" } else { kind_hint };
            let final_mime = if kind_hint == "auto" { "text/plain" } else { mime_type };
            Ok(FilePreviewPayload {
                path: rel,
                name,
                kind: final_kind.to_string(),
                mime_type: final_mime.to_string(),
                language: language.map(str::to_string).or_else(|| Some("text".to_string())),
                size_bytes,
                truncated,
                line_count: Some(line_count),
                content: Some(text),
                data_url: None,
                note: truncated.then(|| "Truncated at 512 KB for responsive preview".to_string()),
            })
        }
    }
}

pub async fn handle_files_tree(
    State(_state): State<AppState>,
    Query(q): Query<FileTreeQuery>,
) -> Response {
    let root_trimmed = q.root.trim();
    if root_trimmed.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "root query parameter is required" })),
        )
            .into_response();
    }
    let root_canon = match fs::canonicalize(Path::new(root_trimmed)) {
        Ok(p) if p.is_dir() => p,
        Ok(_) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "root is not a directory" })),
            )
                .into_response();
        }
        Err(err) => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "ok": false, "error": format!("root not found: {err}") })),
            )
                .into_response();
        }
    };
    let limit = q.limit.unwrap_or(300).clamp(1, 1000);
    let mut entries = Vec::new();
    walk_files_tree(&root_canon, &root_canon, 0, limit, &mut entries);
    Json(json!({
        "ok": true,
        "at": now_ms(),
        "root": root_canon.to_string_lossy(),
        "count": entries.len(),
        "entries": entries,
    }))
    .into_response()
}

pub async fn handle_files_preview(
    State(state): State<AppState>,
    Query(q): Query<FilePreviewQuery>,
) -> Response {
    match build_file_preview(&state.config.deck_home, &q.root, &q.path) {
        Ok(preview) => Json(json!({
            "ok": true,
            "at": now_ms(),
            "preview": preview,
        }))
        .into_response(),
        Err((status, code, error)) => (
            status,
            Json(json!({
                "ok": false,
                "code": code,
                "error": error,
            })),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp_ws(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("magpie-files-{label}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn file_preview_supports_formats_and_blocks_traversal_and_secrets() {
        let root = tmp_ws("preview");
        let deck_home = root.join("deck-home");
        let ws = root.join("project");
        fs::create_dir_all(&deck_home).unwrap();
        fs::create_dir_all(&ws).unwrap();

        fs::write(ws.join("README.md"), "# Hello\n\nMapleOS").unwrap();
        fs::write(ws.join("config.json"), r#"{"ok":true}"#).unwrap();
        fs::write(ws.join(".env"), "API_KEY=secret").unwrap();
        fs::write(ws.join("logo.png"), [137u8, 80, 78, 71, 13, 10, 26, 10]).unwrap();
        fs::write(ws.join("data.bin"), [0u8, 1, 2, 3]).unwrap();
        fs::write(root.join("outside.txt"), "nope").unwrap();

        let md = build_file_preview(&deck_home, &ws.to_string_lossy(), "README.md").unwrap();
        assert_eq!(md.kind, "markdown");
        assert_eq!(md.line_count, Some(3));
        assert!(md.content.unwrap().contains("# Hello"));

        let js = build_file_preview(&deck_home, &ws.to_string_lossy(), "config.json").unwrap();
        assert_eq!(js.kind, "json");

        let img = build_file_preview(&deck_home, &ws.to_string_lossy(), "logo.png").unwrap();
        assert_eq!(img.kind, "image");
        assert!(img.data_url.unwrap().starts_with("data:image/png;base64,"));

        let bin = build_file_preview(&deck_home, &ws.to_string_lossy(), "data.bin").unwrap();
        assert_eq!(bin.kind, "binary");
        assert!(bin.content.is_none());

        let env_err = build_file_preview(&deck_home, &ws.to_string_lossy(), ".env").unwrap_err();
        assert_eq!(env_err.0, StatusCode::FORBIDDEN);
        assert_eq!(env_err.1, "SENSITIVE_FILE_BLOCKED");

        let trav_err =
            build_file_preview(&deck_home, &ws.to_string_lossy(), "../outside.txt").unwrap_err();
        assert_eq!(trav_err.0, StatusCode::FORBIDDEN);
        assert_eq!(trav_err.1, "PATH_TRAVERSAL_DENIED");

        let _ = fs::remove_dir_all(&root);
    }
}

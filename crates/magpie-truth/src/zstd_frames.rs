use std::fs::File;
use std::io::Read;
use std::path::Path;

use ruzstd::StreamingDecoder;

pub const ZSTD_MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];

/// Finds all ascending candidate offsets matching the 4-byte zstd frame magic.
pub fn find_frame_starts(bytes: &[u8]) -> Vec<usize> {
    let mut out = Vec::new();
    if bytes.len() < 4 {
        return out;
    }
    let mut i = 0;
    while i + 4 <= bytes.len() {
        if bytes[i..i + 4] == ZSTD_MAGIC {
            out.push(i);
            i += 4;
        } else {
            i += 1;
        }
    }
    out
}

fn decode_single_slice(slice: &[u8]) -> Result<Vec<u8>, String> {
    let mut decoder = StreamingDecoder::new(slice).map_err(|e| format!("zstd-init:{e}"))?;
    let mut out = Vec::new();
    decoder
        .read_to_end(&mut out)
        .map_err(|e| format!("zstd-read:{e}"))?;
    Ok(out)
}

/// Decodes single-frame `.zst` or concatenated multi-frame `.zstd` bytes into plain bytes.
/// If a trailing frame is truncated/corrupted, returns the cleanly decoded prefix frames
/// alongside a non-empty `error` note rather than discarding valid prefix history.
pub fn decompress_zstd_stream(bytes: &[u8]) -> (Vec<u8>, Option<String>) {
    if bytes.is_empty() {
        return (Vec::new(), None);
    }

    let starts = find_frame_starts(bytes);
    if starts.is_empty() {
        return (Vec::new(), Some("decode:invalid-zstd-header".to_string()));
    }
    if starts[0] != 0 {
        return (Vec::new(), Some("decode:invalid-zstd-header".to_string()));
    }

    if starts.len() == 1 {
        return match decode_single_slice(bytes) {
            Ok(out) => (out, None),
            Err(err) => (Vec::new(), Some(format!("decode:{err}"))),
        };
    }

    let mut out = Vec::new();
    let mut last_err: Option<String> = None;
    let mut i = 0;
    while i < starts.len() {
        let start = starts[i];
        let mut decoded = false;
        // Merge up to 6 candidates in case the magic sequence appears randomly inside a compressed block.
        let max_span = (starts.len() - i).min(6);
        for span in 1..=max_span {
            let end = if i + span < starts.len() {
                starts[i + span]
            } else {
                bytes.len()
            };
            if end <= start {
                continue;
            }
            match decode_single_slice(&bytes[start..end]) {
                Ok(mut chunk) => {
                    out.append(&mut chunk);
                    i += span;
                    decoded = true;
                    last_err = None;
                    break;
                }
                Err(err) => {
                    last_err = Some(format!("decode:{err}"));
                }
            }
        }
        if !decoded {
            break;
        }
    }

    (out, last_err)
}

/// Decodes all frames and fails only when zero bytes could be recovered AND an error occurred.
pub fn decompress_zstd_all(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let (out, err) = decompress_zstd_stream(bytes);
    if out.is_empty() {
        if let Some(e) = err {
            return Err(e);
        }
    }
    Ok(out)
}

/// Reads plain `.jsonl` (up to `max_bytes`) or `.zst`/`.zstd` decompressed UTF-8 text.
pub fn read_transcript_text(path: &Path, max_plain_bytes: usize) -> Result<String, String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let is_zst = name.ends_with(".zst") || name.ends_with(".zstd");
    let mut file = File::open(path).map_err(|e| format!("unread:{e}"))?;
    if !is_zst {
        let mut limited = file.take(max_plain_bytes as u64);
        let mut buf = Vec::new();
        limited
            .read_to_end(&mut buf)
            .map_err(|e| format!("unread:{e}"))?;
        return Ok(String::from_utf8_lossy(&buf).into_owned());
    }

    let mut raw = Vec::new();
    file.read_to_end(&mut raw)
        .map_err(|e| format!("unread:{e}"))?;
    let (decoded, err) = decompress_zstd_stream(&raw);
    if decoded.is_empty() {
        if let Some(e) = err {
            return Err(e);
        }
    }
    Ok(String::from_utf8_lossy(&decoded).into_owned())
}

//! Spill-to-Disk Large Output Handler and Zero-LLM-Cost Tool-Result Pruner.
//!
//! Absorbs `deepseek-harness` `packages/spill` & `packages/compaction/tool-result-pruner`:
//! - Oversized tool outputs (> `max_inline_bytes`) are atomically written to `.maple/spill/<id>.txt`
//!   so context windows never explode; the model receives a bounded preview plus exact path/line stats.
//! - Before invoking an LLM for context compaction, older tool results beyond `keep_recent_tool_msgs`
//!   are deterministically pruned at zero token cost.

use std::fs;
use std::path::{Path, PathBuf};

use crate::events::KernelMessage;

pub const DEFAULT_MAX_INLINE_BYTES: usize = 16 * 1024;
pub const DEFAULT_PREVIEW_CHARS: usize = 1_200;

#[derive(Debug, Clone)]
pub struct SpillOutcome {
    pub content: String,
    pub spilled_path: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SpillManager {
    spill_dir: PathBuf,
    max_inline_bytes: usize,
    preview_chars: usize,
}

impl SpillManager {
    pub fn new(spill_dir: PathBuf) -> Self {
        Self {
            spill_dir,
            max_inline_bytes: DEFAULT_MAX_INLINE_BYTES,
            preview_chars: DEFAULT_PREVIEW_CHARS,
        }
    }

    pub fn with_limits(mut self, max_inline_bytes: usize, preview_chars: usize) -> Self {
        self.max_inline_bytes = max_inline_bytes.max(128);
        self.preview_chars = preview_chars.max(64);
        self
    }

    pub fn spill_dir(&self) -> &Path {
        &self.spill_dir
    }

    /// Returns inline content if within budget; otherwise writes full output atomically to disk
    /// and returns a compact preview handle.
    pub fn maybe_spill(&self, call_id: &str, raw_output: &str) -> SpillOutcome {
        if raw_output.len() <= self.max_inline_bytes {
            return SpillOutcome {
                content: raw_output.to_string(),
                spilled_path: None,
            };
        }

        let safe_id: String = call_id
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
            .take(64)
            .collect();
        let _ = fs::create_dir_all(&self.spill_dir);
        let file_path = self.spill_dir.join(format!("{safe_id}.txt"));
        let tmp_path = self.spill_dir.join(format!("{safe_id}.txt.tmp"));
        let wrote_ok = fs::write(&tmp_path, raw_output.as_bytes())
            .and_then(|_| fs::rename(&tmp_path, &file_path))
            .is_ok();

        let total_lines = raw_output.lines().count();
        let total_bytes = raw_output.len();
        let head: String = raw_output.chars().take(self.preview_chars).collect();

        if wrote_ok {
            let path_str = file_path.to_string_lossy().to_string();
            SpillOutcome {
                content: format!(
                    "{head}\n\n[MAPLE_SPILL: full output ({total_bytes} bytes, {total_lines} lines) written to `{path_str}`. Read specific line ranges with `read_file` if needed.]"
                ),
                spilled_path: Some(path_str),
            }
        } else {
            SpillOutcome {
                content: format!(
                    "{head}\n\n[TRUNCATED: {total_bytes} bytes, {total_lines} lines]"
                ),
                spilled_path: None,
            }
        }
    }
}

/// Model-free deterministic pruner: keeps the most recent `keep_recent_tool_msgs` tool results
/// untouched and compacts older verbose tool results down to `max_old_chars`.
/// Returns the number of tool messages pruned.
pub fn prune_old_tool_results(
    messages: &mut [KernelMessage],
    keep_recent_tool_msgs: usize,
    max_old_chars: usize,
) -> usize {
    let tool_indices: Vec<usize> = messages
        .iter()
        .enumerate()
        .filter_map(|(i, m)| (m.role == "tool").then_some(i))
        .collect();

    if tool_indices.len() <= keep_recent_tool_msgs {
        return 0;
    }

    let cutoff = tool_indices.len() - keep_recent_tool_msgs;
    let mut pruned = 0usize;
    let keep_chars = max_old_chars.max(64);

    for &idx in &tool_indices[..cutoff] {
        let cur_len = messages[idx].content.chars().count();
        if cur_len > keep_chars {
            let head: String = messages[idx].content.chars().take(keep_chars).collect();
            let tool_name = messages[idx]
                .tool_name
                .as_deref()
                .unwrap_or("tool");
            messages[idx].content = format!(
                "{head}\n...[PRUNED old `{tool_name}` result: {cur_len} chars -> {keep_chars} chars]"
            );
            pruned += 1;
        }
    }

    pruned
}

import React, { useCallback, useEffect, useMemo, useState } from "react";
import type { FilePreviewPayload, FileTreeEntry } from "../lib/apiTypes";
import type { DeckClient } from "../lib/client";
import type { Lang } from "../lib/i18n";

interface FilePreviewerProps {
  client: DeckClient | null;
  lang: Lang;
  rootPath: string;
  initialFilePath?: string | null;
  onAttachFile?: (relPath: string) => void;
  onNotice?: (msg: string) => void;
}

function fmtBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / (1024 * 1024)).toFixed(2)} MB`;
}

function renderInlineMarkdown(text: string): React.ReactNode[] {
  const parts = text.split(/(`[^`]+`|\*\*[^*]+\*\*)/g);
  return parts.map((seg, idx) => {
    if (seg.startsWith("`") && seg.endsWith("`") && seg.length > 2) {
      return (
        <code key={idx} className="fp-inline-code">
          {seg.slice(1, -1)}
        </code>
      );
    }
    if (seg.startsWith("**") && seg.endsWith("**") && seg.length > 4) {
      return <strong key={idx}>{seg.slice(2, -2)}</strong>;
    }
    return <React.Fragment key={idx}>{seg}</React.Fragment>;
  });
}

function SafeMarkdownView({ content }: { content: string }) {
  const lines = content.split(/\r?\n/);
  const blocks: React.ReactNode[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];
    if (line.trim().startsWith("```")) {
      const lang = line.trim().slice(3).trim();
      const codeLines: string[] = [];
      i++;
      while (i < lines.length && !lines[i].trim().startsWith("```")) {
        codeLines.push(lines[i]);
        i++;
      }
      i++;
      blocks.push(
        <div key={`code-${i}`} className="fp-md-codewrap">
          {lang && <div className="fp-md-codelang mono">{lang}</div>}
          <pre className="fp-md-pre mono">{codeLines.join("\n")}</pre>
        </div>
      );
      continue;
    }

    const headingMatch = line.match(/^(#{1,4})\s+(.*)$/);
    if (headingMatch) {
      const level = headingMatch[1].length;
      const body = renderInlineMarkdown(headingMatch[2]);
      if (level === 1) blocks.push(<h1 key={`h-${i}`} className="fp-md-h1">{body}</h1>);
      else if (level === 2) blocks.push(<h2 key={`h-${i}`} className="fp-md-h2">{body}</h2>);
      else blocks.push(<h3 key={`h-${i}`} className="fp-md-h3">{body}</h3>);
      i++;
      continue;
    }

    if (line.trim().startsWith("> ")) {
      const quoteLines: string[] = [];
      while (i < lines.length && lines[i].trim().startsWith("> ")) {
        quoteLines.push(lines[i].trim().slice(2));
        i++;
      }
      blocks.push(
        <blockquote key={`q-${i}`} className="fp-md-quote">
          {renderInlineMarkdown(quoteLines.join(" "))}
        </blockquote>
      );
      continue;
    }

    if (/^\s*[-*+]\s+/.test(line)) {
      const items: string[] = [];
      while (i < lines.length && /^\s*[-*+]\s+/.test(lines[i])) {
        items.push(lines[i].replace(/^\s*[-*+]\s+/, ""));
        i++;
      }
      blocks.push(
        <ul key={`ul-${i}`} className="fp-md-list">
          {items.map((it, idx) => (
            <li key={idx}>{renderInlineMarkdown(it)}</li>
          ))}
        </ul>
      );
      continue;
    }

    if (!line.trim()) {
      i++;
      continue;
    }

    blocks.push(
      <p key={`p-${i}`} className="fp-md-p">
        {renderInlineMarkdown(line)}
      </p>
    );
    i++;
  }

  return <div className="fp-md">{blocks}</div>;
}

export const FilePreviewer: React.FC<FilePreviewerProps> = ({
  client,
  lang,
  rootPath,
  initialFilePath = null,
  onAttachFile,
  onNotice,
}) => {
  const zh = lang === "zh";
  const [entries, setEntries] = useState<FileTreeEntry[]>([]);
  const [filter, setFilter] = useState("");
  const [loadingTree, setLoadingTree] = useState(false);
  const [treeError, setTreeError] = useState<string | null>(null);
  const [selectedPath, setSelectedPath] = useState<string>(initialFilePath ?? "");
  const [preview, setPreview] = useState<FilePreviewPayload | null>(null);
  const [loadingPreview, setLoadingPreview] = useState(false);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [rawMode, setRawMode] = useState(false);
  const [copied, setCopied] = useState(false);

  const loadTree = useCallback(async () => {
    if (!client || !rootPath.trim()) {
      setEntries([]);
      setTreeError(null);
      return;
    }
    setLoadingTree(true);
    setTreeError(null);
    try {
      const res = await client.listFilesTree(rootPath.trim(), 400);
      setEntries(res.entries);
      if (!selectedPath && res.entries.length > 0) {
        const readme = res.entries.find(
          (e) => !e.isDir && e.name.toLowerCase() === "readme.md"
        );
        const firstFile = readme ?? res.entries.find((e) => !e.isDir);
        if (firstFile) setSelectedPath(firstFile.path);
      }
    } catch (err) {
      setEntries([]);
      setTreeError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoadingTree(false);
    }
  }, [client, rootPath, selectedPath]);

  useEffect(() => {
    setSelectedPath(initialFilePath ?? "");
    setPreview(null);
    setPreviewError(null);
  }, [rootPath, initialFilePath]);

  useEffect(() => {
    void loadTree();
  }, [loadTree]);

  useEffect(() => {
    if (!client || !rootPath.trim() || !selectedPath) {
      setPreview(null);
      return;
    }
    let alive = true;
    setLoadingPreview(true);
    setPreviewError(null);
    setRawMode(false);
    void client
      .previewFile(rootPath.trim(), selectedPath)
      .then((res) => {
        if (!alive) return;
        setPreview(res.preview);
      })
      .catch((err) => {
        if (!alive) return;
        setPreview(null);
        setPreviewError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (alive) setLoadingPreview(false);
      });
    return () => {
      alive = false;
    };
  }, [client, rootPath, selectedPath]);

  const filteredEntries = useMemo(() => {
    const q = filter.trim().toLowerCase();
    const filesOnly = entries.filter((e) => !e.isDir);
    if (!q) return filesOnly.slice(0, 220);
    return filesOnly
      .filter((e) => e.path.toLowerCase().includes(q))
      .slice(0, 220);
  }, [entries, filter]);

  const formattedJson = useMemo(() => {
    if (!preview || preview.kind !== "json" || !preview.content) return null;
    try {
      return {
        valid: true,
        text: JSON.stringify(JSON.parse(preview.content), null, 2),
      };
    } catch {
      return { valid: false, text: preview.content };
    }
  }, [preview]);

  const handleCopy = async () => {
    if (!preview?.content) return;
    try {
      await navigator.clipboard.writeText(preview.content);
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    } catch {
      onNotice?.(zh ? "无法访问剪贴板" : "Clipboard access denied");
    }
  };

  if (!rootPath.trim()) {
    return (
      <div className="empty-box">
        {zh
          ? "当前会话或项目未绑定本地目录，无法加载文件预览。"
          : "No local workspace path attached to preview files."}
      </div>
    );
  }

  return (
    <div className="fp-shell">
      <aside className="fp-rail">
        <div className="fp-rail-head">
          <input
            className="md-input"
            style={{ flex: 1, fontSize: 11.5 }}
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            placeholder={zh ? "筛选文件名或路径…" : "Filter files…"}
          />
          <button
            type="button"
            className="md-btn sm"
            disabled={loadingTree}
            onClick={() => void loadTree()}
            title={zh ? "刷新目录" : "Refresh"}
          >
            {loadingTree ? "…" : "↻"}
          </button>
        </div>

        <div className="muted mono fp-root-label" title={rootPath}>
          {rootPath}
        </div>

        {treeError ? (
          <div className="notice-line warn" style={{ fontSize: 11.5 }}>
            {treeError}
          </div>
        ) : (
          <div className="fp-rail-list">
            {filteredEntries.length === 0 ? (
              <div className="muted" style={{ fontSize: 11.5, padding: 8 }}>
                {loadingTree
                  ? zh
                    ? "扫描目录中…"
                    : "Scanning files…"
                  : zh
                    ? "未找到匹配文件"
                    : "No matching files"}
              </div>
            ) : (
              filteredEntries.map((item) => (
                <button
                  key={item.path}
                  type="button"
                  className={`fp-file-item${selectedPath === item.path ? " active" : ""}`}
                  onClick={() => setSelectedPath(item.path)}
                  title={item.path}
                >
                  <span className="fp-file-path mono">{item.path}</span>
                  <span className="muted tabular-nums" style={{ fontSize: 10, flexShrink: 0 }}>
                    {fmtBytes(item.size)}
                  </span>
                </button>
              ))
            )}
          </div>
        )}
      </aside>

      <section className="fp-preview">
        {!selectedPath ? (
          <div className="empty-box">
            {zh
              ? "从左侧选择任意代码、Markdown、JSON、图片、PDF 或音视频文件即可实时预览。"
              : "Select any code, Markdown, JSON, image, PDF, or media file from the left to preview."}
          </div>
        ) : loadingPreview ? (
          <div className="muted" style={{ padding: 16 }}>
            {zh ? "正在加载文件预览…" : "Loading preview…"}
          </div>
        ) : previewError ? (
          <div className="notice-line warn">{previewError}</div>
        ) : preview ? (
          <>
            <header className="fp-preview-head">
              <div style={{ minWidth: 0 }}>
                <div className="mono" style={{ fontSize: 12.5, fontWeight: 650, overflow: "hidden", textOverflow: "ellipsis" }}>
                  {preview.path}
                </div>
                <div className="session-meta tabular-nums" style={{ marginTop: 4 }}>
                  <span className="md-pill">{preview.kind}</span>
                  {preview.language && <span className="md-pill mono">{preview.language}</span>}
                  <span className="muted">{fmtBytes(preview.sizeBytes)}</span>
                  {preview.lineCount != null && (
                    <span className="muted">
                      {preview.lineCount} {zh ? "行" : "lines"}
                    </span>
                  )}
                  {preview.truncated && (
                    <span className="md-pill warn">{zh ? "已截断 512KB" : "Truncated"}</span>
                  )}
                  {formattedJson && (
                    <span className={`md-pill ${formattedJson.valid ? "ok" : "bad"}`}>
                      {formattedJson.valid ? "Valid JSON" : "Invalid JSON"}
                    </span>
                  )}
                </div>
              </div>

              <div style={{ display: "flex", gap: 6, flexWrap: "wrap", flexShrink: 0 }}>
                {preview.kind === "markdown" && (
                  <button
                    type="button"
                    className="md-btn sm"
                    onClick={() => setRawMode((v) => !v)}
                  >
                    {rawMode ? (zh ? "渲染视图" : "Rendered") : zh ? "源码" : "Source"}
                  </button>
                )}
                {preview.content != null && (
                  <button type="button" className="md-btn sm" onClick={() => void handleCopy()}>
                    {copied ? (zh ? "已复制" : "Copied") : zh ? "复制" : "Copy"}
                  </button>
                )}
                {onAttachFile && (
                  <button
                    type="button"
                    className="md-btn sm primary"
                    onClick={() => onAttachFile(preview.path)}
                  >
                    + {zh ? "引用到对话" : "Attach to Chat"}
                  </button>
                )}
              </div>
            </header>

            {preview.note && (
              <div className="notice-line warn" style={{ marginBottom: 8, fontSize: 11.5 }}>
                {preview.note}
              </div>
            )}

            <div className="fp-preview-body">
              {preview.kind === "markdown" && preview.content != null && !rawMode ? (
                <SafeMarkdownView content={preview.content} />
              ) : preview.kind === "image" && preview.dataUrl ? (
                <div className="fp-media-stage">
                  <img src={preview.dataUrl} alt={preview.name} className="fp-image" />
                </div>
              ) : preview.kind === "pdf" && preview.dataUrl ? (
                <object
                  data={preview.dataUrl}
                  type="application/pdf"
                  className="fp-pdf"
                  aria-label={preview.name}
                >
                  <div className="empty-box">
                    {zh ? "当前 WebView 不支持内嵌 PDF 渲染。" : "Embedded PDF viewer unavailable."}
                  </div>
                </object>
              ) : preview.kind === "audio" && preview.dataUrl ? (
                <div className="fp-media-stage">
                  <audio controls src={preview.dataUrl} style={{ width: "100%", maxWidth: 480 }} />
                </div>
              ) : preview.kind === "video" && preview.dataUrl ? (
                <div className="fp-media-stage">
                  <video controls src={preview.dataUrl} style={{ maxWidth: "100%", maxHeight: 440 }} />
                </div>
              ) : preview.content != null ? (
                <div className="fp-code mono">
                  {(formattedJson && !rawMode ? formattedJson.text : preview.content)
                    .split(/\r?\n/)
                    .map((line, idx) => (
                      <div key={idx} className="fp-code-line">
                        <span className="fp-code-ln tabular-nums">{idx + 1}</span>
                        <span className="fp-code-txt">{line || " "}</span>
                      </div>
                    ))}
                </div>
              ) : (
                <div className="empty-box">
                  <div style={{ fontWeight: 600 }}>{preview.name}</div>
                  <div className="muted mono" style={{ fontSize: 11.5, marginTop: 4 }}>
                    {preview.mimeType} · {fmtBytes(preview.sizeBytes)}
                  </div>
                </div>
              )}
            </div>
          </>
        ) : null}
      </section>
    </div>
  );
};

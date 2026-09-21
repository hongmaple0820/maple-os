# MapleOS 详细实施计划方案

> 版本：v1.0 | 日期：2026-06-30

## 时间线总览

```
Week 1-2:   P0 修复（Desktop + Docker + .gitmodules 删除）
Week 3-4:   真实 LLM Provider + Model Provider Trait 统一
Week 3-6:   WASM 插件 ABI（wasmtime + 插件 SDK）
Week 5-8:   RAG Pipeline（LanceDB 内嵌 + 分块 + Rerank）
Week 6:     CLI 一键体验（maple init → 60s 可用）
Week 7-12:  可视化构建器 Round-Trip（React Flow → IR YAML → Rust）
Week 8:     Fair-Code 许可 + 执行定价模型
Week 9-10:  模板中心（10 个初始模板 + 社区提交）
Week 13-16: Curator 自改进循环（skill 使用跟踪 + 压缩 + prompt 自优化）
Week 14-17: 多 Agent 拓扑原语（round-robin/selector/swarm/hierarchical）
Week 16-18: OpenTelemetry 原生追踪
Week 18-20: 多渠道发布（Slack/Discord/Webhook/嵌入式 SDK）
Week 20-24: 插件市场 v1（签名 + 发布 + 浏览 + 收入分成）
持续:       server/main.rs 6352 行拆分 + v3/page.tsx 2098 行拆分
```

---

## 1. P0 阻塞修复（第 1-2 周）

### 1.1 删除 .gitmodules（根治 Docker）

`core/scale-engine` 是 git submodule 但从不在 workspace members 中。删除 `.gitmodules` 后 Docker 不再需要特殊处理。

```bash
git rm .gitmodules
git commit -m "chore: remove unused scale-engine submodule"
```

**验收**：`git clone` 后直接 `cargo build` 成功，无需 `--recurse-submodules`

### 1.2 Desktop 构建验证

已修复：build.rs exe_name()、cross-env、cookie=0.18、targets 明确列表。推 tag 验证 CI 是否产出安装包。

**验收**：Release Assets 包含 .deb/.AppImage/.dmg/.exe/.msi

### 1.3 Docker 构建验证

已修复：Dockerfile + Dockerfile.allinone 都创建 stub src/lib.rs。推 tag 验证。

**验收**：`docker pull ghcr.io/hongmaple0820/maple-os:latest` 可运行

---

## 2. WASM 插件 ABI（第 3-6 周）

### 架构

```
MapleOS Server (Rust)
  └── WasmPluginHost (wasmtime)
       ├── load_plugin(.wasm) → Instance
       ├── call_tool(id, input) → output
       ├── capability_check(fs/net/cpu/mem)
       └── resource_limits(timeout/memory)
```

### 实施步骤

| # | 步骤 | 投入 |
|---|---|---|
| 1 | 添加 wasmtime 依赖到 maple-gateway | 1 天 |
| 2 | 定义 WasmPlugin trait（实现 Skill） | 2 天 |
| 3 | 插件加载：.wasm → Wasmtime Instance | 3 天 |
| 4 | 宿主函数导入（maple_log/maple_http/maple_kb_search） | 3 天 |
| 5 | 能力令牌（fs/net/cpu/mem 权限声明） | 2 天 |
| 6 | 插件 SDK：@mapleos/plugin-sdk npm 包 | 3 天 |
| 7 | 示例插件：web-search-wasm | 2 天 |
| 8 | API：POST /api/v3/plugins 上传 + GET /api/v3/plugins 列表 | 2 天 |
| 9 | MCP tools/list 自动暴露 WASM 插件 | 1 天 |

### 插件 SDK 示例

```typescript
import { defineTool } from "@mapleos/plugin-sdk";

export default defineTool({
  name: "web-search",
  parameters: { query: { type: "string", required: true } },
  capabilities: ["net:http"],
  async execute({ query }) {
    const res = await fetch(`https://api.search.com?q=${query}`);
    return { results: await res.json() };
  }
});
// → maple plugin build → web-search.wasm
```

**验收**：WASM 插件可上传、可调用、无 fs 权限的插件被拦截、超时自动终止

---

## 3. 真实 LLM Provider 集成（第 3-4 周）

| # | 步骤 | 投入 |
|---|---|---|
| 1 | 验证 DeepSeek adapter（API key） | 1 天 |
| 2 | 验证 Qwen adapter（阿里云） | 1 天 |
| 3 | 验证 Ollama 本地（ollama serve） | 1 天 |
| 4 | config/llm.toml 多 provider 配置示例 | 0.5 天 |
| 5 | 前端 Settings 页面 provider 配置流程 | 1 天 |

**验收**：配置 API key 后 `maple chat send "你好"` 返回真实回复

---

## 4. 一等 RAG Pipeline（第 5-8 周）

### 架构

```
上传文档 → Chunking(recursive/semantic) → Embedding → LanceDB 存储
提问 → Query Embedding → Vector Search + BM25 → Hybrid Merge → Rerank → Top-K
```

| # | 步骤 | 投入 |
|---|---|---|
| 1 | 添加 lancedb 依赖到 maple-kb | 1 天 |
| 2 | LanceDBVectorStore 实现 VectorSearch trait | 3 天 |
| 3 | 3 种分块策略：fixed-size/recursive/semantic | 3 天 |
| 4 | Reranker trait + LLM-based reranker | 2 天 |
| 5 | KB 上传 API 增强（自动分块+嵌入+存储） | 2 天 |
| 6 | KB 搜索 API 增强（混合检索+rerank） | 2 天 |
| 7 | 前端 KnowledgeManager 集成 | 3 天 |
| 8 | ACL 过滤在检索时生效 | 2 天 |

**配置**：
```toml
# config/kb.toml
[chunking]
strategy = "recursive"
chunk_size = 512
overlap = 50
[embedding]
provider = "ollama"
model = "nomic-embed-text"
[vector_store]
type = "lancedb"  # 零配置内嵌
[reranker]
enabled = true
type = "llm"
```

**验收**：上传文档自动分块+嵌入，搜索返回带来源标注的结果，ACL 过滤生效

---

## 5. 可视化构建器 Round-Trip（第 7-12 周）

### IR 设计

```yaml
# agent-definition.yaml
version: 1
name: "research-assistant"
nodes:
  - id: trigger
    type: manual
    position: { x: 100, y: 100 }
  - id: search
    type: tool
    tool: "web-search"
    params: { query: "${trigger.input}" }
    depends_on: [trigger]
  - id: summarize
    type: llm
    model: "deepseek-chat"
    prompt: "Summarize: ${search.results}"
    depends_on: [search]
edges:
  - { from: trigger, to: search }
  - { from: search, to: summarize }
```

| # | 步骤 | 投入 |
|---|---|---|
| 1 | 定义 Agent IR schema（YAML） | 2 天 |
| 2 | Rust 后端：POST /api/v3/agents/import 加载 IR | 3 天 |
| 3 | Rust 后端：GET /api/v3/agents/:id/export → IR | 2 天 |
| 4 | 前端 React Flow Canvas 组件 | 5 天 |
| 5 | 节点类型组件（LLM/Tool/Trigger/Condition/Memory/KB/HTTP/Code） | 5 天 |
| 6 | Canvas → IR 序列化 | 3 天 |
| 7 | IR → Canvas 反序列化 | 3 天 |
| 8 | 变量引用面板（${node.output}） | 2 天 |
| 9 | 保存/加载/版本管理 | 2 天 |
| 10 | 一键运行 | 2 天 |

**验收**：拖拽节点连线形成 DAG，保存为 YAML，重新加载恢复，一键运行

---

## 6-10. 其他模块概要

| 模块 | 周期 | 投入 | 对标 |
|---|---|---|---|
| Model Provider Trait 统一 | 第 4-5 周 | 8 天 | Dify 50+ provider |
| CLI 一键体验 | 第 6 周 | 9 天 | DeepSeek Harness dsh |
| Fair-Code 许可 + 定价 | 第 8 周 | 5 天 | n8n Fair-Code |
| 模板中心 | 第 9-10 周 | 10 天 | community.n8n.io |
| Curator 自改进 | 第 13-16 周 | 17 天 | Hermes Curator |
| 多 Agent 拓扑 | 第 14-17 周 | 15 天 | AutoGen Studio |
| OpenTelemetry | 第 16-18 周 | 9 天 | AutoGen 企业级 |
| 多渠道发布 | 第 18-20 周 | 12 天 | Coze 一键发布 |
| 插件市场 v1 | 第 20-24 周 | 14 天 | Coze 市场 |

---

## 持续技术债务清理

### server/main.rs 拆分（6352 行 → 50 行 + 模块）

```
server/src/
├── main.rs       # 50 行：启动 + 路由注册
├── auth.rs       # 认证 handler
├── chat.rs       # Chat + Stream handler
├── workflow.rs   # Workflow CRUD + run
├── kb.rs         # KB index/search
├── memory.rs     # Core/Archival memory
├── rbac.rs       # RBAC handler
├── sandbox.rs    # Cloud sandbox
├── channel.rs    # Channel integration
├── hitl.rs       # Interrupt + checkpoint
└── middleware.rs # Auth + audit + rate_limit
```

### v3/page.tsx 拆分（2098 行 → 200 行 + 组件）

```
apps/web/src/app/v3/
├── page.tsx              # 200 行：布局 + 路由
└── components/
    ├── left-menu.tsx
    ├── chat-area.tsx
    ├── task-board.tsx
    ├── shared.ts
    └── artifacts.tsx
```

---

## 优先级矩阵

```
         高影响                           低影响
高 ┌──────────────────────────┬─────────────────────┐
   │ ① P0: Desktop/Docker 修复 │ OpenTelemetry       │
紧 │ ② P0: 真实 LLM           │ 多渠道发布           │
迫 │ ③ WASM 插件 ABI          │ 插件市场             │
   │ ④ 可视化构建器            │                     │
   │ ⑤ RAG Pipeline           │                     │
   ├──────────────────────────┼─────────────────────┤
   │ Model Provider Trait     │ main.rs 拆分        │
低 │ CLI 一键体验              │ v3/page.tsx 拆分    │
   │ Fair-Code + 定价          │                     │
   │ 模板中心                  │                     │
   │ Curator 自改进            │                     │
   │ 多 Agent 拓扑             │                     │
   └──────────────────────────┴─────────────────────┘
```

## 本周立即行动

1. **删除 `.gitmodules`** → 根治 Docker
2. **推 v2.2.0 tag** → 验证 Desktop + Docker CI
3. **配置真实 LLM** → DeepSeek API key 验证对话
4. **设计 WASM 插件 ABI** → 输出设计文档
5. **设计 Agent IR schema** → 输出 YAML 格式规范

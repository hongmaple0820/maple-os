# MapleOS Web Showcase — 官网 + 控制台参考实现

> 日期：2026-10-11
> 分支：dev（基于 v2.1.0 · HEAD 8bc78b8）
> 形态：独立 Next.js 16 单页应用（官网 + Web 控制台 Demo），非 `apps/web` 的替代品，
> 而是一份**可直接参考落地的产品级 Web 实现规格**。

---

## 1. 这是什么

基于 MapleOS v2.1.0 产品能力，构建的一套完整 Web 展示与控制台参考实现：

- **官网视图**：Hero / 核心特性 / L1-L6 六层架构 / 四大产品亮点交互演示
  （Workflow Canvas 模拟执行、统一执行事实链、人机群聊、LLM 智能路由）/
  三层记忆与自我进化 / 性能基准 / 社区
- **控制台视图**：对齐 v2 工作站的 9 模块信息架构（5 可用 + 4 预告），
  其中 5 个模块为真实可用功能：
  - **工作台**：4 指标卡 + 近 7 日执行分布 + Agent 负载 Top6（recharts）+ 执行事实链活动流 + 系统信息
  - **对话**：多会话管理 + LLM 多轮上下文（最近 12 轮）+ Markdown/代码高亮渲染 + 建议 chips
  - **工作流**：SVG DAG 画布（5 种节点类型配色对齐真实产品）+ 模拟执行事件回放（700ms/步）+ 运行历史
  - **Agent 中心**：卡片网格 + 心跳状态 + 注册/编辑/三态切换/删除（完整 CRUD）
  - **知识库**：BM25 风格混合检索（CJK 2-gram + 标题加权 + top_k=8）+ 相关度评分条 + ★ learning 治理徽章 + 文档入库

## 2. 技术栈与映射

| 层 | Showcase 实现 | 对应 MapleOS 真实实现 |
|---|---|---|
| 前端框架 | Next.js 16 (App Router) + React 19 | apps/web（Next.js 15） |
| UI 体系 | Tailwind 4 + shadcn/ui（New York）+ maple 主题 token | shadcn/ui + HSL 变量 |
| 数据层 | Prisma + SQLite + TanStack Query（30s 轮询） | SQLite + 直接 SQL + 30s 自动刷新 |
| AI | z-ai LLM SDK（服务端专用）+ MapleOS 产品知识 system prompt | maple-llm 路由（14+ Provider） |
| 状态色 | SOURCE_STYLES（8 来源）/ NODE_STYLES（5 节点）/ AGENT_STATUS（4 态） | ExecutionTimeline / Workflow Canvas / AgentManager 同款配色 |

设计 token 从本仓库 `apps/web/src/app/globals.css` 与 `docs/2026-06-04-prodoct/` 提取：
品牌蓝 `#2563EB`、渐变 `#1a56DB → #2563EB → #06B6D4`（logo 同源）、
执行链来源色（chat 蓝 / workflow 紫 / task 靛 / approval 橙 / agent 绿 / tool 黄 / scheduler·system 灰）、
节点色（trigger 灰 / llm 蓝 / tool 黄 / condition 绿 / human_approval 红）。

## 3. 数据模型（7 表）

```
Agent          { name, description, model, status, tags, skills, tasksDone, heartbeat }
Workflow       { name, description, status, version, nodes: WorkflowNode[] }   // nodes 为 JSON
WorkflowRun    { workflowId, status(5 态), input, output, error, durationMs, startedAt, completedAt }
KbDocument     { title, sourceType(5 类), content, chunkCount, isLearning }
ChatSession    { title }  ─ ChatMessage { sessionId, role, content }
Activity       { source(8 类), eventType, title, detail }   // 统一执行事实链
```

与 `migrations/` 的对应关系：`agents`↔001/002、`workflows`↔001/005、`kb_documents`↔001、
`chat_messages`↔001/007、`execution_events`↔014。**无列表基元类型**（tags/skills/nodes 存字符串，序列化层解析）。

## 4. API 契约

| 端点 | 方法 | 行为 |
|---|---|---|
| `/api/bootstrap` | GET | 幂等种子 + 全量快照 |
| `/api/agents` · `/api/agents/[id]` | GET/POST · PATCH/DELETE | Agent CRUD |
| `/api/workflows` | GET | 列表（含 runCount/lastRunAt） |
| `/api/workflows/[id]/runs` | GET | 运行历史（desc, top50） |
| `/api/workflows/[id]/run` | POST | 模拟执行：70% 成功 / 15% 待审批 / 15% 失败，返回 `{run, events[]}` 供前端逐节点动画回放，事件同步写入 Activity |
| `/api/kb?query=` | GET | 无 query 列表；有 query BM25 风格混合检索（top_k=8，score+snippet） |
| `/api/kb` | POST | 入库（自动分块 512 字/块） |
| `/api/dashboard` | GET | stats + 近 7 日执行分布 + Agent 负载 Top6 + 活动流 15 条 |
| `/api/chat` | GET/POST/DELETE | 会话列表/消息 · LLM 多轮（失败回滚用户消息 502）· 删除会话 |

## 5. QA 记录（agent-browser 端到端）

- 官网 7 区块渲染 ✓；亮点 4 Tab 交互（模拟执行日志 / 审批卡批准拒绝 / 路由轮播）✓
- 控制台 5 模块全流程：工作流带参运行→事件回放→历史刷新 ✓；LLM 对话回环（~1s）✓；
  Agent CRUD 全周期（注册→菜单→删除确认）✓；知识库检索（相关度条+snippet）✓
- 主题明暗切换 ✓；390px 移动端无横向溢出 ✓；短内容页页脚吸附视口底（sticky footer）✓
- ESLint 0 error 0 warning；无水合警告；浏览器控制台零错误

## 6. 对主仓库的采纳建议

1. **apps/web 升级参考**：Showcase 的 StatePanel 五态规范、来源/节点配色常量、
   scoreTier 三档相关度配色可直接回移 `apps/web/src/components`。
2. **v3 控制台原型**：人机群聊演示（ToolCall 卡 + 审批进度卡）即 `mapleos_v3_interactive_design_system.html`
   11.3 节的代码化表达，可作为 v3 DM/群聊前端的交互基线。
3. **混合检索演示语义**：top_k=8 + 标题加权 + CJK 2-gram 的评分口径与
   `core/maple-kb`（BM25+Embedding）行为对齐，可移植为 `retriever.rs` 的 Web 端等价测试夹具。

## 7. 已知限制

- 工作流运行为**模拟**（加权随机 + 事件回放），非真实 DAG 调度；后续可接 `maple-engine` executor
- LLM 单轮阻塞式（非 SSE 流式）；SDK 实例每请求新建，可优化为复用
- 知识库检索为 BM25 风格近似（无真实向量），语义等价演示用途

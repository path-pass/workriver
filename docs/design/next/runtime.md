# next：agent 运行时、命令、身份、审批、会话恢复

主文档是 [README.md](README.md)。本文定：agent 怎样被启动和持有、Claude 和 Codex 的适配层、
身份、manager / teamlead / worker 用的命令、审批、会话挂掉后怎样接手、模型分工。

## 1. 进程

每台机器上三种进程，没有第四种：

| 进程 | 数量 | 做什么 |
|---|---|---|
| 守护进程（`workriver node`，暂定名） | 每台机器一个 | 持有本机的库；执行业务规则；启动 sidecar；同步；本机 API（HTTP，只听 `127.0.0.1`）。页面机器上另外开页面服务 |
| sidecar | 每个 agent 一个 | 启动并持有 harness 进程（子进程管道）；把对话写进自己的日志文件；作为客户端连守护进程。不碰库 |
| 命令行（`workriver …`） | 每次调用一个 | agent 和人都用它，走本机 API |

页面机器连别的机器时另有一个 `ssh` 子进程（[code.md](code.md) 第 4 节），它只是管道。

**连接只有一种**（用户 11-30 定）：谁找守护进程都是 HTTP，要长连接的升级成 WebSocket，
都带令牌，都从同一个入口进（第 4 节）。

| 谁 | 怎么连 | 方向 |
|---|---|---|
| 命令行 | HTTP 请求 | |
| 页面 | HTTP + 变更流 | |
| sidecar | `ws://127.0.0.1:<端口>/api/sidecar`，sidecar 主动连 | 指令下行（发话、取消、回答、读日志、关闭），事件上行（状态、待答审批、日志位置、关闭结果） |
| 另一台机器 | `/api/peer` 的 WebSocket，经 ssh 管道（[code.md](code.md) 第 4 节） | 双向：同步、现取、订阅 |
| agent ↔ sidecar | 子进程的标准输入输出 | 不变 |

不再有 Unix socket、`host.key` 握手、`caller.sock`。

sidecar 独立于守护进程：守护进程重启，agent 不断；sidecar 发现连接断了就按退避重连，
连上后先报当前状态（代次、状态、待答审批、日志位置）。sidecar 死了，连接就断，不用心跳。

## 2. sidecar

现有托管实现（`docs/design/hosted-agent.md`，`crates/workriver/src/runtime/acp/`）里下面这些
做法经过了审查和实测，新的 sidecar 照做。照做的是做法，不是文件：代码按新结构写，
旧结构不保留，也不并存。

**照做**

- 实例目录（`<data>/agents/<id>/`）、独占锁、日志文件 `journal.jsonl` 和它的分页读取。
  sidecar 不在时守护进程只读地打开日志文件。
- 一个在途回合，不排队；发话带投递键，同一个键只写一次。
- 关闭：只有活着的 sidecar 给自己的子进程组发信号，一个截止时间，结果只写一次。
- 残留进程：环境变量标记 `WORKRIVER_AGENT=<id>/<generation>/<tag>`，关闭时清扫，
  守护进程随时可列出标记属于已关闭或未知 agent 的进程，人可关一个或全部。
  清掉环境变量的进程找不到，这是已知的限制。

**不要**

- `host.sock`、`host.key`、对端进程检查（`host/peer.rs`）和握手名额：改为 sidecar 带令牌连出去。
- Codex 配置与计费核对。
- 审批的截断、按预算取消、「不完整只能拒绝」。审批请求整条保留，大的单独存文件。
- 日志里的原生帧（只进 sidecar 自己的诊断日志）。
- 守护进程对 sidecar 的定时采样：状态由 sidecar 推，由写入驱动。

**sidecar 协议**（WebSocket 上的 JSON-RPC）是守护进程和 harness 之间唯一的边界。
守护进程、规则、页面只认这套协议和 workriver 自己的事件（文本、推理、工具调用、工具结果、
审批请求、用量、压缩、回合结束），不认任何 harness。

| 方向 | 消息 |
|---|---|
| sidecar → 守护进程（连上时） | `hello {agent, generation, session?, state, pending, head, harness, capabilities}` |
| 守护进程 → sidecar | `prompt {key, text}` · `cancel` · `answer {request, option}` · `read {after, limit}` · `request {key}` · `close` |
| sidecar → 守护进程（通知） | `state` · `pending {added, settled}` · `head` · `closed` · `quota {until}` · `compacted` |

## 3. 适配层：一处

「一处」的含义取决于 Claude 的接法，所以先说两个候选。原先的「Rust 宿主 + Node 桥接」
不再考虑。

### 3.1 Codex

`codex app-server --listen stdio://`，原生 JSON-RPC，沿用 `runtime/acp/codex/`。
审批的选项按 Codex 给的原样提供（r4 设计 5.2 的对照表仍然有效）。

### 3.2 Claude：A 和 B，用户未定

| | A. Rust sidecar 直连 `claude` 的双向 JSON 流 | B. sidecar 整个用 Node / TypeScript 写，进程内用官方 Agent SDK |
|---|---|---|
| 进程 | sidecar（Rust）→ 用户装的 `claude` | sidecar（Node）→ SDK 起的 `claude` |
| 每台机器的依赖 | 无新增 | Node，加锁定版本的 SDK 包 |
| 现有 Rust 宿主（`runtime/acp/`，约 3000 行） | 其中的进程持有、关闭、日志可以作素材搬进新结构 | 全部用 TS 重写：关闭、子进程组信号、残留清扫、日志、投递键 |
| 关闭的保证 | 现有做法：`waitid` + `WNOWAIT` 持有组首，组号不会被复用 | Node 没有这个调用。要么接受更弱的保证（信号可能发给被复用的进程号），要么带一个原生扩展 |
| Codex | 同一个 sidecar | Codex 的适配也用 TS 写，仍是一种 sidecar；Rust 里不再有 agent 运行时的代码。不留「Rust sidecar 给 Codex、Node sidecar 给 Claude」两种并存 |
| 协议由谁跟 | 我们。输出格式有文档；双向控制帧（`control_request`、`can_use_tool`、`interrupt`）只见于官方 SDK 的源码 | Anthropic：`query()`、`canUseTool`、`interrupt()`、`resume` 是文档化的接口 |
| 版本兼容 | **按能力握手**：启动时发 `initialize`，核对回应里有没有需要的控制请求种类；缺哪项就拒绝启动并说出缺什么。不设版本号白名单，内部版本只要接口兼容就能用 | SDK 的版本和 `claude` 的版本要成对锁定 |
| 内存 | 一个 Rust 进程（几 MB） | 每个 agent 一个 Node 进程（几十 MB） |
| 别人怎么做 | 调研里没有见到 | Orca、T3 Code 都用 SDK |
| 代码语言 | 一种 | 两种（Rust + TS），两套构建和测试 |

**适配层隔离在哪**

- 选 A：`workriver-agents/src/adapter/` 是唯一认识 harness 的目录，`codex/` 和 `claude/`
  各实现下面的接口；sidecar 的其余部分不认 harness。

```rust
trait Adapter {
    fn start(&mut self, launch: &Launch) -> Result<Session>;      // 新会话；含能力握手
    fn resume(&mut self, launch: &Launch, session: &str) -> Result<Session>;
    fn prompt(&mut self, text: &str) -> Result<()>;
    fn interrupt(&mut self) -> Result<()>;
    fn answer(&mut self, request: &RequestKey, option: &OptionId) -> Result<()>;
    fn next(&mut self) -> Result<Event>;                           // 阻塞读下一个事件
    fn shutdown(&mut self);
}
```

- 选 B：sidecar 是仓库里单独的一个 TS 包（`sidecar/`），里面同样只有 `adapter/` 认识
  harness，`codex` 和 `claude` 各一个，接口与上面相同。`workriver-agents` 只剩 sidecar 协议的
  消息类型和守护进程一侧的句柄。

两种选法下都只有一种 sidecar。守护进程、规则、同步、页面只认 sidecar 协议（第 2 节的表），
选哪个都不改。但 sidecar 本体用哪种语言写，N2 开工前必须定：**N0 先做，结论出来再开 N2。**
sidecar 协议有一套与语言无关的测试（脚本化的 harness + 对 sidecar 的黑盒检查）。

**推荐 A，以 N0 的结果为条件。** 理由：每台机器不用装 Node；全系统一种语言；关闭时能持有
组首（`waitid` + `WNOWAIT`），不会把信号发给被复用的进程号。这三条都不是为了留住旧代码。
它的风险只有一个：控制帧没有文档。能力握手把这个风险变成「启动时明确失败」，而不是运行中
出怪事。N0 若发现控制帧在两个相邻版本间就不兼容，或者 auto 审批的回调经它拿不全，就改选 B，
整个 sidecar 用 TS 写。
说明：附件调研报告当时推荐的是 SDK 路线，理由是接口有文档；它比较的是已被排除的混合方案。

`Launch` 是：工作目录、模型、审批方式（来自地点的 `approvals`）、要放进子进程环境的变量
（标记、agent 的令牌、本机 API 的地址）。

### 3.3 Claude 的验收项（选哪个都要过，过了才算能替代终端）

调研只在模拟端点上验证了协议行为，下面这些都还没有用真实订阅验过：

1. 用户正常登录的原版 `claude`，订阅额度，Opus：多轮收发。
2. auto 审批下四种情况各收到什么：hook 返回 ask、命中 `permissions.ask` 规则、分类器拒绝、
   连续拒绝后退回确认。收到回调才出审批卡；分类器的拒绝显示原因。
3. 中途取消后同一会话能继续。
4. 进程退出后用会话编号恢复。
5. 标记穿过 Claude、工具 shell、MCP 服务、后台派生进程；旧代次的关闭不碰新代次。
6. 主回合结束后后台子 agent 仍发审批请求时的行为（T3 Code 记录过这个问题）。
7. 项目指令、skills、MCP、用户 hooks 的加载与在终端里一致。
8. 5 个并行会话的内存和 CPU 实测值，记进文档。
9. （只对 A）能力握手：对本机现有版本和至少一个相邻版本，握手结果与实际行为一致。
10. （只对 B）不带原生扩展时的关闭：组首退出后进程号被复用的窗口有多大，能否接受。

## 4. 身份：一套令牌，一个入口

人、manager、teamlead、worker、sidecar、别的机器，都凭令牌。守护进程的 HTTP 入口做三件事，
只在这一处做：**令牌 → 主体 → `authorize(主体, 动作, 目标)`**。之后的代码不再问「你是谁」。

| 主体 | 令牌从哪来 | 令牌绑定什么 | 怎么带 |
|---|---|---|---|
| 人（页面） | 登录时签发 | 人 | cookie |
| 人（命令行） | 守护进程首次启动时生成，存在数据目录里 | 人 | 环境里有 `WORKRIVER_USER=1` 时命令行才读它并发送（人在自己的 shell 配置里设） |
| agent（manager、teamlead、worker） | **workriver 启动它时签发** | agent 的 `id`、角色、所属项目和 intent、代次 | sidecar 放进它的环境（`WORKRIVER_TOKEN`），命令行发送 |
| sidecar | 启动它时签发 | agent 的 `id`、代次；只能用 `/api/sidecar` | 同上，另一个变量 |
| 另一台机器 | 登记机器时签发，第一次连接时经 ssh 交给对方保存 | 机器的 `id`；只能用 `/api/peer`（同步、现取） | 连接的 `hello` |
| 没有令牌 | | | 拒绝 |

- 令牌是 32 字节随机数，存在本机的 `token` 表里（不同步），不出现在任何输出和日志里。
- agent 关闭或换代，它和它的 sidecar 的令牌即作废。带旧令牌的请求被拒绝并说明
  「这个 agent 已关闭 / 已换代」，不会被当成别人。
- 角色的范围（哪个项目、哪个 intent）在签发时写定，判断权限时仍从库里读当前的行
  （例如 intent 已被放弃）。
- 它取代：按进程祖先 / TTY / 窗格识别调用者、`host.key` 握手、`machine_router` 白名单、
  `x-workriver-pid`。「另一台机器只能做什么」不再是一张路由白名单，而是权限表里
  「机器」这个主体的一行。
- 防的是弄错（把一个 agent 当成另一个、当成人、当成已关闭的那一代）。不防同一账户下的进程
  互读环境变量或令牌文件。
- agent 的命令只到本机的守护进程，不跨机器。

**人的写入只在页面机器上**。人写的行归页面机器；在别的机器上人的命令行只能读。

## 5. 命令：manager、teamlead、worker 都用同一套，不知道底下是什么

```
workriver agent start <name> --role worker --harness <h> [--model <m>] [--dir <目录>] [--task <任务>]
workriver agent prompt <agent> <text>
workriver agent read <agent> [--after N] [--limit N]
workriver agent status <agent>
workriver agent cancel <agent>
workriver agent close <agent> [--wait]
workriver agent list
workriver agent processes [--close …]            # 残留进程；关闭只有人能做
workriver approval list | show <id> | answer <id> <option>   # answer 只有人能做
```

- 启动立刻返回（`starting`），之后的状态从 `agent` 行读。命令里没有运行时、sidecar、
  harness 协议这些词。
- 谁能指挥谁，见主文档的权限表。简述：teamlead 指挥自己 intent 里的 worker；manager 不指挥
  别人 team 里的 agent；人可以给任何 agent 发话。
- teamlead 由守护进程在收到委派时启动，manager 由页面机器的守护进程启动。这两种不用命令启动。
- **worker 只有一种来路**（用户 11-30 定）：teamlead 用 `workriver agent start` 创建。
  harness 自带的子 agent、teamlead 自己起的进程都不是 worker：任务不能交给它们
  （`task.agent_id` 只能是 `agent` 表里的一行），它们没有令牌，不能交付任务。
  harness 的子 agent 作为一个 agent 自己干活时的内部手段不禁止，它的输出记在那个 agent 的
  日志里并标出来源。teamlead 的指引里写明这一条。
- agent 之间的话都经 `quote`（现有 `server/delivery/quote.rs`）包起来再交给对方。

### 5.1 审批

1. harness 发来审批请求 → sidecar 记进日志，推 `pending` → 守护进程写一行 `approval`
   （摘要和选项），agent 的状态成为 `blocked`。
2. 行同步到页面机器。页面在侧边栏该 intent 上标「等你」，在对话里显示审批卡。
   打开卡片时经连接现取整条请求。
3. 人选一个选项 → 页面机器写 `decision`（`kind = approval`）。
4. 同步到 agent 所在机器 → 守护进程经 WebSocket 交给 sidecar（`answer`）→ sidecar 回给 harness →
   `approval.state` 改成 `settled`，写 `receipt`。
5. agent 所在机器掉线时，审批卡显示「未送达」；agent 一直等到连上。workriver 不替人回答。

agent 不替别的 agent 回答审批：`approval answer` 只接受人。

地点的 `approvals` 列（`ask` / `auto`）在启动 agent 时交给 harness，决定它自己放行什么。
workriver 自己不判断该不该放行。

### 5.2 页面上的对话

- 与 manager、与 teamlead 的对话是 `message` 行，两边都同步，掉线时也能看历史。
- agent 的输出（文本、工具调用、差分）在 sidecar 的日志里，页面打开时现取并订阅更新。
- 人在页面上给 agent 发话：写一行 `message`（`to` 指定 agent 时发给它；否则发给该对话的
  manager 或 teamlead）。目标机器的守护进程在 agent 空闲时交给它，写 `receipt`。
  agent 正忙就留着，等 `idle` 的推送再交，不轮询。
- 取消一个回合：页面上的「停止」→ `decision`（`kind = cancel`）→ 同一条路。

## 6. 会话恢复：只靠库里的记录接手

### 6.1 什么会让会话断

| 情况 | 守护进程怎么知道 | 做什么 |
|---|---|---|
| sidecar 或 harness 进程没了（崩溃、机器重启） | 连接 EOF；启动时核对 | agent 成为 `stopped`；按 6.2 恢复 |
| 上下文被压缩 | sidecar 的 `compacted` 通知 | 给 agent 发一条：「上下文刚被压缩，运行 `workriver brief`」 |
| 额度用完 | sidecar 从 harness 的错误里认出并通知（`quota`），守护进程写 `machine_harness.quota = exhausted` 和恢复时间 | 按 6.3 |
| manager 随页面服务停止 | 正常关闭 | 下次启动按 6.2 |

### 6.2 恢复的两步

1. **先试 harness 自己的恢复**：新开一个 sidecar（`generation + 1`），用 `agent.session`
   让它恢复原会话。成功则对话接上，再发一条 `workriver brief` 的提示让它核对现状。
2. **恢复不了就开新会话**：sidecar 起一个新会话，第一条提示是角色说明加 `workriver brief` 的输出。

teamlead 和 manager 自动恢复（它们是 intent 和项目能继续的前提）。worker 不自动恢复：
teamlead 从状态里看到它 `stopped`，自己决定恢复还是换人。

### 6.3 `workriver brief`：接手说明

它只读库，按调用者的角色输出当前要知道的一切。新会话不需要旧会话的任何记忆。

| 角色 | 内容 |
|---|---|
| teamlead | intent 的目标和委派说明（含抄进来的规则）；接替或分出时前一个 intent 的 handoff；每条分支线的状态、分支、handoff；每个任务的状态、做它的 agent、交付说明；未决定的 finding；等人的 gate、未答的审批、未送达的消息；自己 team 里每个 agent 的状态；人和 manager 最近的消息；最近的 `note` |
| manager | 每个 intent 的状态、地点、机器是否在线；合并队列；未完成的 `todo`；等人的事；`orphan` 列表；每个地点的能力和权限；人最近的消息 |
| worker | 自己的任务全文；它依赖的任务的交付说明和 handoff；盲审时只有自己的任务 |

这就是为什么任务、分支线、intent 结束时必须写 handoff，以及为什么进度要写 `note`：
`brief` 的质量只取决于库里有什么。agent 的指引里写明：做了决定就 `workriver note`。

**额度用完**：`brief` 和状态里显示哪个 harness 到什么时候恢复。teamlead 的 harness 额度用完时，
地点的模型分工允许换另一家就换（开新会话，靠 `brief`）；不允许就停在 `stopped`，页面显示
「等额度，〈时间〉恢复」，到时间由守护进程恢复（一个按时刻触发的定时器，不是轮询）。

### 6.4 长期规则的入口

本阶段不建表。规则的读和写只在一处说明：manager 指引里的 `rules` 一节，内容是
「用本机的 memriver 读写；委派时把相关规则抄进 `intent.brief`」。代码里没有规则的读写。
下一阶段集成 memriver 时只换这一节（和它指向的命令）。

## 7. 模型分工

人给的规则例如：实现用 Claude，审查用 Codex；修复用 Codex，修复的审查用 Claude；
额度用完就停，不换人。

- **规则放在项目上**：`project.staffing`，JSON，页面的项目设置里编辑。

```json
{ "implement": ["claude:opus"], "review": ["codex"], "fix": ["codex"], "fix_review": ["claude"],
  "review_differs": true, "when_exhausted": "pause" }
```

- **能力放在机器上**：`machine_harness`（装了哪些、是否登录、额度）。地点的能力就是它所在
  机器的这些行，加上地点自己的权限列。
- **落点一：委派时**。manager 选地点时，`workriver site list` 把每个地点按 `staffing` 标成
  「齐全」「缺审查方（没有 codex）」「额度用完到〈时间〉」。委派到不齐全的地点需要人确认。
- **落点二：启动 agent 时**。`agent start --task <任务>` 按任务的种类和 `staffing` 检查
  `--harness`；`review_differs` 为真时，审查任务的 harness 厂商必须不同于被审任务交付者的。
  不符合就拒绝，并说出该用哪家。这是业务规则里的一条检查，不是运行时的事。
- **额度用完**：`when_exhausted` 是 `pause` 时不允许换另一家顶替，任务停着，页面显示原因；
  是 `any` 时允许。
- team 只在一台机器上，所以审查方也必须在这台机器上可用。不可用时只有两条路：等，或由
  manager 接替到另一台机器。这是「team 整体只在一台机器上」的直接后果（主文档第 9 节）。

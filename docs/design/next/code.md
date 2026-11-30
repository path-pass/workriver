# next（第 2 版）：请求的路径、反应、机器间的连接、现有代码、划分

主文档是 [README.md](README.md)。代码的划分按用户的要求放在最后一节（第 6 节），
在功能都定了之后重新划，不沿用第 1 版的 9 个 crate。

## 1. 一个请求怎样走

```text
命令行 / 页面 / sidecar / 对端
   │  HTTP 或其上的 WebSocket（127.0.0.1）
   ▼
入口：令牌 → 主体
   ▼
所属的模块：authorize(主体, 动作, 目标) → 读库检查 → 一次写入
   ▼
存储：唯一的写连接上一个事务（改行、取变更集、核对归属、存包）→ 提交
   ▼
提交后的变更通知 →  各模块自己的反应（第 2 节）
                    同步：把新包推给对端 / 告诉页面机器「有变化」
                    页面服务：告诉页面哪些东西变了
```

读不经过写连接：每个读的地方用只读连接直接查表。

## 2. 反应

「行变了，所以要做点什么」只有一种写法，本机写入和同步收到的包触发的是同一段代码。
所以单机和跨机器走同一条路。

- 每个模块自己声明它对哪些表的变化有反应，并自己实现。没有一个集中的「反应表」，
  也没有一个什么都管的执行器。
- 反应先读库判断，再做事。要写库就走自己模块的写入；要对外做事（启动 agent、给 agent 发话）
  就调 agent 运行时模块的接口。
- **反应的主体是「本机的 workriver」**，它能做的事在权限表里单列一行
  （[README.md](README.md) 第 5 节），不借用人的或 agent 的权限。

| 模块 | 对什么变化有反应 | 做什么 |
|---|---|---|
| 工作（`work`） | `intent` 委派到本机的地点 / `start_try` 变了 | 写 `team`，请 agent 运行时启动 teamlead；失败记 `team.failed` |
| | `intent` 成为 `abandoned` | 请 agent 运行时关闭该 team 的 agent；`team.stopped` |
| | `merge` 出现或变了 | 在 intent 频道发系统消息 @teamlead |
| 输入（`inputs`） | `gate_answer`、`approval_answer`、`agent_order` 到了 | 各自的核对、执行、写结果（[inputs.md](inputs.md)） |
| 对话（`workriver-chat`） | 别的机器写的消息到了，而本机是排序机器 | 写 `chat_order` |
| agent 运行时（`agents`） | 有 agent 该被交付的消息；sidecar 报 `idle` | 取 `pending_for`，经 sidecar 发出，标记 |
| | sidecar 的各种通知 | 写 `agent`、`approval`、`machine_harness`；回合结束时调对话的 `mark_turn_ended` |
| 同步（`sync`） | 本机 `packet` 有了新包 | 页面机器：推给各对端。别的机器：发 `changed` |
| 页面服务 | 任何变更 | 告诉订阅的页面 |

- 需要等的东西不放内存：等 agent 空闲再交付的消息就是「没有 `chat_delivery` 的消息」，
  sidecar 报 `idle` 时查出来。
- 守护进程启动时每个模块跑一遍自己的补偿（[runtime.md](runtime.md) 第 7.3 节）。
- 重连后的顺序（先收齐，再落实项目级状态，再处理输入）由同步模块在收齐后才放行
  输入和消息的反应来保证（[data.md](data.md) 第 5.4 节）。

## 3. 机器之间的连接

### 3.1 一条一直开着的连接

页面机器对每台机器起一个子进程：

```
ssh -o ServerAliveInterval=10 -o ServerAliveCountMax=3 -o BatchMode=yes <目标> workriver link
```

`workriver link` 在对方机器上连它本机守护进程的 `/api/peer`（WebSocket；守护进程没在跑就先
拉起来），把自己的标准输入输出和这条 WebSocket 接起来。于是两个守护进程之间有一条双向的
连接。上面只走同步：对方的「有变化」通知，和页面机器发起的拉取、推送
（[data.md](data.md) 第 5.3 节）。

- **总是页面机器连出去。** 别的机器不需要能连回来，也不需要彼此能连。
- **必须常开**（实测：常开 p95 13.7 ms；每次新开通道约 214 ms）。
- **断线的发现**：子进程退出或 EOF。连接「黑洞」（对方没了但 TCP 没断）靠 ssh 自己的
  保活在约 30 秒内让子进程退出。页面上「掉线」的判定就是这个子进程不在。
- **重连**：按退避（2 秒起，翻倍到 60 秒，连上满 60 秒后复位；本机从睡眠醒来立刻连）。
  人在页面上点「重连」立刻试一次。连上后先 `hello` 对版本和身份。
- **同步探针里两台远端先后在测试中途 ssh 失联，原因没查明。** 所以 N5 的验收包括：
  连接在传输中途被杀、对方机器重启、对方守护进程被杀、黑洞，四种情况下都能自己恢复，
  数据不丢不重。

### 3.2 远端守护进程

第一次 `workriver link` 拉起它，此后它独立于连接运行。机器重启后到下一次连接前它不在，
那台机器上的 agent 也都不在；连接拉起它后按 [runtime.md](runtime.md) 第 7 节恢复。
要它开机自启由用户自己配（文档给出 launchd / systemd 的写法）。

### 3.3 现取：另开通道

附件、agent 的输出、整条审批请求、机器负载、地点的现查不走同步那条连接，免得大块数据
挡住对话。它们各用一个经 ssh 连接复用（ControlMaster）新开的通道：

```
ssh <目标> workriver fetch blob <sha256>
ssh <目标> workriver fetch journal <agent> --after N [--follow]
ssh <目标> workriver fetch approval <id>
ssh <目标> workriver fetch site <dir>
```

- 新开通道约 100 ms，对「点开看」可以接受。
- 看 agent 的输出时用 `--follow`：通道开着，新的输出一行一行过来；关掉视图就关通道。
- 代码差分照现在的做法：scan 的 ssh 执行器在对方机器上跑 git。
- 别的机器上的 agent 要读人上传的附件（在页面机器上）：它的守护进程经同步那条连接向
  页面机器发一个通知「请把附件 X 送来」，页面机器用一个 `fetch` 通道反向写过去
  （`workriver fetch put`）。这是唯一一处别的机器向页面机器要东西。

## 4. 现有代码：可作素材的与弃用的

原则：重做就做彻底。不为留住旧代码迁就旧结构；旧机制去掉，不并存。「可作素材」指这段
代码的做法或内容在新结构里仍然对，写新代码时可以搬过来改；放不进新结构就重写。

### 4.1 可作素材

| 现有路径 | 用在哪 | 说明 |
|---|---|---|
| `crates/workriver-scan/`（整个 crate） | 原样 | 读 git、差分、文件树、ssh 执行器 |
| `crates/workriver/src/runtime/acp/host/{mod,close,instance}.rs` | sidecar | 进程持有、`waitid` + `WNOWAIT` 的关闭、实例目录和锁。去掉 `host.sock`、`host.key`、`peer.rs`、审批截断、计费拒绝；改成连出去的 WebSocket 客户端 |
| `runtime/acp/journal.rs`、`journal/reader.rs` | sidecar | 日志与分页读 |
| `runtime/acp/codex/` | sidecar 的 `adapter/codex/` | 翻译可用；回复只有简化的几种，完整选项要补 |
| `server/hosted/leftovers.rs`、`common/process.rs` 的标记扫描和信号部分 | sidecar 与 agent 运行时 | 残留进程。要加「发信号前重新核对」和「无法核实」一类 |
| `crates/workriver/tests/hosted.rs`、`tests/__fixtures__/hosted_app_server.rs` | sidecar 协议测试 | 脚本化的 Codex |
| `runtime/ssh.rs` 的退避（`Pace`）和睡眠唤醒检测 | 连接 | 隧道参数和 `publish` 不要 |
| `server/delivery/quote.rs` | 对话的交付提示 | 别人写的文字进提示前的唯一出口 |
| `workriver-core/src/work/{tasks,findings,gates}.rs`、`access/blind.rs` | 工作模块 | 只取规则本身（任务的形状、finding 的决定）。它们是对内存 `State` 的函数，要改写成对表的读写 |
| `server/files/{store,target}.rs` | 附件 | 落盘、内容寻址、原子写 |
| `server/http/{guard,assets,error,drain}.rs`、`access/auth.rs` | 入口与页面服务 | Host/Origin 检查、嵌入的页面、登录会话。`guard.rs` 改成唯一的鉴权入口 |
| `server/machines/metrics/`（采样、探针、告警、历史）、前端 `machines/` 的负载部分 | 机器负载模块 | **保留**，作为单独的模块。它读的进程归属从 `agents` 模块取 |
| `server/http/page_load.rs`、前端 `api/initial-requests.ts`、`common/diagnostics/`、`workriver perf` | 页面性能日志 | 保留机制，路由换成新的（[perf.md](perf.md) 第 4 节） |
| `common/config/harness.rs` | sidecar | harness 表（种类、模型参数） |
| `cli/{client,guide}.rs` | 命令行 | 客户端、内嵌指引。命令树重写 |
| `frontend/web/src/{ui,content,lib,i18n,theme.ts}` | 原样 | 基础组件、Markdown、图、三种语言的框架 |
| `frontend/web/src/code/`、`attachments/`、`session/` | 原样，换读取接口 | 差分、提交、附件查看、登录 |
| `frontend/web/src/work/{Activity,Nodes,layout}.tsx`、`TaskDetail`、`Findings`、`GateForm` | workflow 与任务详情 | 数据形状改成 intent / 分支线 / 任务 |
| `frontend/web/src/conversations/Manager.tsx` 的 `Box`、`Turns.tsx` 的气泡和状态行 | 频道 | 见 [chat.md](chat.md) 第 9 节 |
| `skills/` 的结构和 `workriver guide` | 原样 | 内容重写：只教机制；新增 teamlead 的机制指引 |

### 4.2 弃用

| 现有路径 | 为什么 |
|---|---|
| `workriver-core/src/records/`（`Body` 67 种事件、`State`、`prepare` / `apply`）、`workriver-data/`、`ports/` | 换成关系表和变更集 |
| `runtime/herdr/`、`runtime/composite.rs`、`workriver-core/src/screens/`、`server/terminals/`、前端 `agents/{Gate,TerminalView}.tsx`、`api/terminal.ts` | 没有 Herdr 和终端了 |
| `server/access/{caller,pins}.rs`、进程链规则、`runtime/acp/host/peer.rs`、`host.key` | 身份统一为令牌 |
| `runtime/follow.rs`、`ssh.rs` 的隧道与 `publish`、`machine_router`、`x-workriver-pid` | 连接换成一条管道；agent 的命令不跨机器 |
| workspace、席位、unit、模板库（`planning/templates.rs`、`server/planning/templates.rs`、前端 `Templates.tsx`） | 新模型里没有；模板库首版不带 |
| `server/app/`（`App` 及其 51 个字段、`poll`、`progress.rs`）、`server/conversations/questions.rs` 的 `hand` / `give` / `held` | 换成「没有结果的行 + 各模块的反应」 |
| `workriver ask`、`Thread`、讨论（`conversations/questions.rs`、`discussions.rs`、前端 `Discussion.tsx`、`Turns.tsx` 的 `Questions`）、消息评分、消息里的选项（`choices/`） | 首版不带；对话改成频道 |
| `server/commands/`、`work/commands.rs`、前端 `commands/` | 页面上的「Run a command」不要了 |
| `work/chores.rs`、积压的 finding（`BacklogFinding`）、`skills/workriver-backlog-import/` | 人要做的事在频道里说；不做的 finding 就是 `deferred` |
| `server/views/cache.rs` 的整库快照缓存、`/api/workspace` | 页面按视图读表 |
| `server/delivery/reminders.rs`（卡住、空转、合并的提醒） | 流程的提醒不由产品做 |
| 旧库的任何读取、迁移、兼容代码 | 用户已定 |

## 5. 审查检查项

每个实现任务的审查对照这张表。按审查意见，它们看的是行为和所有权，不是数数。

| # | 检查项 |
|---|---|
| 1 | 每份可变状态有且只有一个所有者（第 6 节的表）。别的模块经它的接口用，不直接读写它的表、文件或内存 |
| 2 | 能从库里读到的状态不在内存里另存一份。内存里只放连接、子进程句柄、订阅者 |
| 3 | 没有「什么都装」的结构体：一个结构体的字段都属于同一份状态。现有 `App` 的 51 个字段是反例 |
| 4 | 等一件事就订阅它（变更通知、sidecar 的通知、子进程退出、EOF）。出现定时器要说明它等的是什么时刻、谁拥有它；用定时读状态来代替通知的退回 |
| 5 | 锁：能用单一所有者加通道就不用锁；用了要说明保护的是哪份状态；不跨 `await` 持锁 |
| 6 | 写库只有存储层那一个写连接。别的连接是只读的 |
| 7 | 一次写入事务只写一条流；需要执行并留结果的，执行和结果在同一个事务 |
| 8 | 「你是谁」只在入口判断一次；每条路由和每个命令都先经 `authorize`；反应以「本机的 workriver」为主体 |
| 9 | 认识 harness 的代码只在 sidecar 的 `adapter/`；认识 ssh 的只在 `link`（和 scan 的执行器） |
| 10 | 对话的五张表只在 `workriver-chat` 里出现 |
| 11 | 不为防 agent 失控加上限、截断、预算。不把工作流规则做成产品规则（只记录和显示） |
| 12 | 没有新旧两套机制并存；不写旧数据的兼容；不为将来预留开关 |
| 13 | 任务的 `agent_id` 只能是 `agent` 表里的行 |
| 14 | 关键路径有反例测试和中断测试：权限的允许与拒绝各有手写的用例；在提交、启动进程、写管道、写结果各边界中断后重启，状态正确 |
| 15 | 界面文字都经 i18n 词典；三种语言同步 |

## 6. 划分

**标准**（用户定的）：有明确的对外接口、而且不该知道别的层的，才做成 crate；其余做成模块。
每个都写明它拥有什么状态、谁能调用它。

### 6.1 crate：四个

| crate | 为什么是 crate | 拥有的状态 | 对外的接口 | 谁能调用 |
|---|---|---|---|---|
| `workriver-store` | 写入规则（一个写连接、session、变更集、归属核对）必须只有一份，谁也不能绕过 | 库文件；`packet`、`meta` 表 | 开库和建表；`write(stream, 主体, 闭包)`；只读连接；变更通知的订阅；按流读包和应用包 | 下面三个之外的所有模块；`workriver-chat` |
| `workriver-chat` | 用户要求对话是独立模块，别人不碰它的表；它不该知道任务、agent、页面 | `message`、`mention`、`chat_order`、`chat_delivery`、`chat_read` 五张表 | [chat.md](chat.md) 第 4 节的接口 | 页面服务、命令行的 API、工作、输入、agent 运行时 |
| `workriver-sidecar` | 它是另一个进程，和守护进程之间只有一套协议；它不该知道库 | 实例目录（锁、日志、审批正文）；harness 子进程 | sidecar 协议（[runtime.md](runtime.md) 第 2 节）的消息类型；`host` 入口；只读地打开一份日志 | 二进制的 `host` 入口；`agents` 模块（只用协议类型和读日志） |
| `workriver-scan` | 现有的，独立于一切 | 无（读 git） | 现有接口 | 页面服务的代码视图；地点的现查 |

依赖：`workriver-chat` → `workriver-store`。`workriver-sidecar`、`workriver-scan`、
`workriver-store` 不依赖我们自己的任何 crate。二进制依赖全部四个。

### 6.2 二进制 `workriver` 里的模块

它们都在一个 crate 里，因为彼此之间的调用是正常的业务调用，没有「不该知道」的关系；
分成 crate 只会多出转接的类型。边界靠下表和审查检查项第 1 条。

| 模块 | 拥有的状态 | 对外 | 谁能调用 |
|---|---|---|---|
| `access` | `token` 表 | 令牌 → 主体；`authorize`；为对话构造 `Scope` | `http`（入口）；各模块的写入前检查 |
| `work` | 项目、地点、intent、team、分支线、任务、finding、合并等表（[data.md](data.md) 第 3 节里不属于别人的） | 每个命令一个函数；`brief`；读视图 | `http`；自己的反应 |
| `inputs` | `gate_answer` / `gate_result`、`approval` / `approval_answer` / `approval_result`、`agent_order` / `agent_order_result` | 写一条输入；读状态；作废 | `http`；自己的反应；`agents`（写 `approval`） |
| `agents` | `agent`、`machine_harness` 表；到每个 sidecar 的连接；sidecar 子进程的句柄 | 启动、恢复、关闭、取消；交付消息；读输出；残留进程 | `work`（启动和关闭 team 的 agent）；`inputs`（回答、取消）；`http`（接住 sidecar 连上来的 WebSocket；读输出）；`metrics`（进程归属） |
| `sync` | 每条流的进度（从 `packet` 读）；`sync_state` 表；到对端的会话 | 页面机器一侧的拉推循环；对端一侧的应答；交接和应急启用；重建项目级数据 | `http`（接住 `/api/peer`）；`link`；人的命令 |
| `link` | `route` 表；`ssh` 子进程 | 开一条到某机器的连接；开一个 `fetch` 通道；连接状态 | `sync`；`http` 的现取 |
| `metrics` | 本机的采样文件 | 采样、告警、历史 | `http` |
| `http` | 监听的端口；页面的登录会话；变更流的订阅者 | 路由；静态页面 | — |
| `cli` | 无 | 命令树；调本机 API；打印 | — |
| `node` | 无 | 装配：开库，把上面的模块接起来，启动 | `main` |

规则：

- `cli` 只经本机 API 说话，不调用上面任何模块的函数（`host`、`node`、`link` 三个入口除外）。
- `node` 只装配，不含任何业务判断或恢复逻辑；恢复在各自的模块里。
- 模块之间只经「对外」一列的接口；不互相读写对方的表。
- `http` 的路由处理只做三件事：取参数、调一个模块的函数、把结果变成回答。

### 6.3 页面（`frontend/web/src`）

方向不变：`app/` → 域 → `content/`、`ui/`、`lib/`；只有 `api/` 说话。

`app/`、`api/`、`projects/`（侧边栏）、`intents/`（workflow、任务详情）、`chat/`（频道、线程、
输入框、系统消息的卡片）、`agents/`（输出、状态、残留进程）、`code/`、`attachments/`、
`machines/`（机器、地点、负载、交接）、`session/`、`content/`、`ui/`、`i18n/`。

每个视图读自己的接口，分页；变更流告诉页面哪个视图的哪些东西变了，页面只重读那一块。
不再有整库的快照。

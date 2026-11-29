# next：代码分层、传输、可作素材的与弃用的、审查检查项

主文档是 [README.md](README.md)。

## 1. crate 划分

分层用 crate 表达：依赖方向由编译器保证，不靠约定和测试去守。

| crate | 层 | 内容 | 依赖我们自己的 |
|---|---|---|---|
| `workriver-model` | 词汇 | 每张表的行类型、枚举、`id`、显示编号的解析与格式化；命令行、页面、守护进程共用的 JSON 形状（`wire/`）。无 IO | 无 |
| `workriver-store` | 表和存储 | 建表与 `schema_version`；唯一的写入函数（归属检查 + 改行 + 变更记录，一个事务）；按表的读取；变更通知 | model |
| `workriver-rules` | 业务规则 | 委派、接替、分出、任务、审查与 finding、gate、合并、handoff 检查、模型分工检查；权限表（`access/`）；`brief`；反应的判定（第 3 节）。无网络、无进程 | model、store |
| `workriver-sync` | 同步 | 取增量、接收（归属检查、版本检查、游标）、整表重发、接管时的转移与 `orphan`。只认一个「能收发帧的通道」接口，不知道 ssh | model、store |
| `workriver-link` | 机器间传输 | 起 `ssh` 子进程、分帧、重连、把一条连接分成几路（同步、现取、订阅）。只管字节和帧 | 无 |
| `workriver-agents` | agent 运行时 | sidecar 协议的消息类型；sidecar 本体（进程、日志、关闭、残留、连守护进程的客户端）、`adapter/codex/`、`adapter/claude/`；守护进程一侧的句柄（起 sidecar、接住它连上来的 WebSocket、发话、读、取消、回答、关闭）。Claude 选 B 时 sidecar 本体和两个 `adapter/` 不在这里，而在仓库顶层的 TS 包 `sidecar/`，这个 crate 只剩协议类型和句柄 | 无 |
| `workriver-scan` | 读 git 和文件树 | 现有 crate，原样 | 无 |
| `workriver-serve` | 页面服务与本机 API | HTTP 与 WebSocket 路由、唯一的鉴权入口（令牌 → 主体）、静态文件、给页面的变更流。每条路由：令牌 → 主体 → `rules` 授权并执行 → 返回。`/api/sidecar` 和 `/api/peer` 鉴权后把连接交给 agents 的句柄和 sync | model、store、rules |
| `workriver`（二进制） | 命令行与装配 | `cli/`（解析、调本机 API、打印）；`node/`（守护进程的装配：打开库，接上 sync、link、agents、serve，执行反应）；`host` 入口 | 全部 |

```text
model ◄── store ◄── rules ◄── serve ◄──┐
              ▲                         │
              └──── sync ◄──────────────┤
link    agents    scan ◄────────────────┴── workriver（cli/、node/）
```

- 箭头只有这些。`rules` 不知道 sync、link、agents、serve。`sync` 不知道 rules（收到的行只查
  归属，不重跑业务规则）。`agents` 和 `link` 不知道库。
- `serve` 需要「现取」（差分、附件、日志）和「agent 句柄」。它定义两个小接口
  （`Fetch`、`Agents`），由 `node/` 用 scan、agents、link 实现后传进来。`serve` 不依赖那三个 crate。
- 「每台机器上跑的进程」不是一个模块：它是 `node/` 里几十行装配，加上各 crate 自己的任务。
- `cli/` 只经本机 API 说话，不链接 store 和 rules 的任何逻辑（`host`、`node` 两个入口除外）。

### 1.1 页面（`frontend/web/src`）

目录按域分，方向不变（`app/` → 域 → `content/`、`ui/`、`lib/`；只有 `api/` 说话）：

`app/`、`api/`、`projects/`（侧边栏：项目 → intent）、`intents/`（workflow、分支线、任务）、
`conversations/`（与 manager、与 teamlead；agent 输出；审批卡）、`attention/`（等你）、
`code/`、`attachments/`、`machines/`（机器、地点、能力与权限、接管）、`session/`、
`content/`、`ui/`、`i18n/`。

页面按需读各自的表（每个视图一个读接口），不再读一份整库快照。

## 2. 一个请求怎样走

```text
命令行 / 页面
   │  HTTP（127.0.0.1；sidecar 和别的机器是其上的 WebSocket）
   ▼
serve：令牌 → 主体
   ▼
rules：authorize(主体, 动作, 目标) → 读表检查 → 一组写入
   ▼
store：一个事务（归属检查、改行、变更记录）→ 提交后发变更通知
   ▼
node：订阅变更通知 →
        rules::react(变更) → 一组效果 → 执行（agents、link）
        sync：推 head 给对方
        serve：推给页面
```

## 3. 反应：收到变更后要做的事

「行变了，所以要做点什么」只有一种写法：

- `rules::react(&变更, &库) -> Vec<Effect>` 是纯判定，读库，返回效果，不做任何事。
- `node/` 里一个执行器按序执行效果。效果是一个封闭的枚举：

| 效果 | 例子 |
|---|---|
| `StartAgent` | 收到委派给本机地点的 `intent` → 写 `team`，启动 teamlead |
| `Prompt` | 收到给本机 agent 的 `message` → 交给它；交付了一个任务 → 告诉 teamlead |
| `AnswerApproval` / `Cancel` | 收到 `decision` |
| `Apply` | 收到 gate、finding、chore、合并结果的 `decision` 或 `merge` → 改本机的行 |
| `StopTeam` | `intent.state` 成为 `abandoned` → 关闭该 team 的 agent |
| `Probe` | 收到新的 `site` → 探测目录，写 `site_probe` |
| `Receipt` | 每个 `Prompt` / `Apply` 之后写回执 |

- 本机写入和同步接收触发同一个函数。所以单机和跨机器走的是同一条路。
- 守护进程启动时对「还没有回执的输入」和「该有 team 而没有的 intent」重跑一次判定，
  补上停机期间漏掉的。
- 等 agent 空闲再交付的消息不放内存：它就是一条没有回执的 `message`，agent 推来 `idle` 时
  按 `to` 查出来交付。

## 4. 机器之间的传输

### 4.1 现状

页面机器对每台机器开一个长期的 `ssh -N`，带 `-L`（转发对方的运行时 socket）和 `-R`
（让对方的命令行回连本机的 HTTP 监听）；另用每次一个的 `ssh` 跑 git（scan 的 ssh 执行器）。
对方的 agent 命令行经 `-R` 直接打到页面机器的 HTTP。断线时待发消息在内存里（`App.held`），
服务一重启就记为未送达。每台机器三个线程，状态靠定时读（5 秒、500 毫秒、20 毫秒）。

### 4.2 方案：沿用 ssh，换掉隧道和 HTTP

**仍用 ssh**：不开新端口、不引入新的认证和证书；用户的机器之间已有 ssh。

**换成一条管道**：页面机器对每台机器起一个子进程

```
ssh <目标> workriver link
```

`workriver link` 在对方机器上连它本机守护进程的 `/api/peer`（WebSocket；守护进程没在跑就先
拉起来），把自己的标准输入输出和这条 WebSocket 接起来。于是页面机器的守护进程和对方的
守护进程之间有一条双向的 JSON-RPC 连接，和 sidecar 的连接是同一种东西、进同一个入口、
凭令牌鉴权（[runtime.md](runtime.md) 第 4 节）。上面跑三样：同步（[data.md](data.md) 第 5 节）、现取
（`fetch.blob`、`fetch.journal`、`fetch.approval`）、订阅（打开着的 agent 对话的更新）。

| | 现状 | 方案 |
|---|---|---|
| 连接 | `-L` + `-R` 隧道，HTTP | 一个 `ssh` 子进程的标准输入输出 |
| 对方的 agent 命令行 | 经隧道打到页面机器 | 只到它本机的守护进程 |
| 掉线对 team 的影响 | 命令行全部失败 | 无：team 在本机继续 |
| 断线的发现 | 定时读 | 子进程退出或 EOF |
| 待发的东西 | 内存 | 库里（未同步的行），重连后从游标续 |
| 远端的落地文件 | `~/.config/workriver/port`、`daemon` | 无 |
| 代码差分 | scan 的 ssh 执行器 | 不变 |

- **方向**：总是页面机器连出去。别的机器不需要能连回来，也不需要彼此能连。
- **重连**：子进程退出后按退避重连（2 秒起，翻倍到 60 秒，连上满 60 秒后复位；睡眠唤醒后
  立刻连）。这是全系统允许的几处定时器之一（第 6 节）。人在页面上点「重连」立刻试一次。
- **远端守护进程的启动**：第一次 `workriver link` 拉起它；此后它独立于连接运行。机器重启后
  到下一次连接前它不在，team 的 agent 也都不在；连接拉起它后按 [runtime.md](runtime.md)
  第 6 节恢复 teamlead。要它开机自启由用户自己配（文档给出 launchd / systemd 的写法），
  workriver 不替用户装。
- **版本**：`hello` 对版本，不一致就停（[data.md](data.md) 第 5.2 节）。
- **附件**在连接里分块传（base64）。附件有大小上限（沿用现有的 `MAX_ATTACHMENT`）。

## 5. 现有代码：可作素材的与弃用的

原则（用户 11-30 定）：重做就做彻底。不为留住旧代码迁就旧结构；旧机制该去掉就去掉，
不留并存，不留过渡开关。下面「可作素材」的意思是：这段代码的做法或内容在新结构里仍然对，
写新代码时可以搬过来改；**它放不进新结构时就重写，不改结构去迁就它。** 审查时以新结构为准。

### 5.1 可作素材

| 现有路径 | 去向 | 说明 |
|---|---|---|
| `crates/workriver-scan/`（整个 crate） | 原样 | 读 git、差分、文件树、ssh 执行器 |
| `crates/workriver/src/runtime/acp/host/{mod,close,instance}.rs` | `workriver-agents/src/host/` | sidecar 的循环、关闭、实例文件和锁。去掉 `host.sock`、`host.key`、`peer.rs`、审批截断、计费拒绝；改成带令牌连出去的 WebSocket 客户端。选 B 时这一行和下面三行只作参照（用 TS 重写） |
| `runtime/acp/journal.rs`、`journal/reader.rs` | `workriver-agents/src/journal/` | 日志与分页读 |
| `runtime/acp/codex/` | `workriver-agents/src/adapter/codex/` | 改成实现 `Adapter`；去掉 `check_config` / `check_layer` |
| `runtime/acp/wire.rs` | `workriver-agents/src/wire.rs` | 分帧与有界读写；`workriver-link` 的分帧照它写 |
| `runtime/acp/service.rs`（起 sidecar、连接代次） | `workriver-agents/src/handle.rs` | 守护进程一侧。连接方向反过来（sidecar 连进来）；去掉定时采样 |
| `server/hosted/leftovers.rs`、`common/process.rs` 的标记扫描和信号部分 | `workriver-agents/src/leftovers.rs` | 残留进程。进程链读取不要 |
| `crates/workriver/tests/hosted.rs`、`tests/__fixtures__/hosted_app_server.rs`、`acp/`、`codex/` | `workriver-agents/tests/` | 脚本化的 Codex，继续用作 sidecar 的进程边界测试 |
| `runtime/ssh.rs` 的 `Pace`（退避）和睡眠唤醒检测 | `workriver-link` | 隧道参数和 `publish` 不要 |
| `server/delivery/quote.rs` | `workriver-rules/src/quote.rs` | agent 和人写的文字进提示前的唯一出口 |
| `workriver-core/src/choices/` | `workriver-model/src/choice/` | 问题的选项（A2UI 子集）及其检查 |
| `workriver-core/src/work/{tasks,findings,gates}.rs`、`access/blind.rs` | `workriver-rules` | 只复用规则本身（任务的形状、finding 的决定、盲审看得见什么）。它们现在是对内存 `State` 的函数，要改写成对表的读写 |
| `server/files/{store,target}.rs` | `workriver-serve/src/files/` | 附件的落盘、内容寻址、原子写 |
| `server/http/{guard,assets,error,drain}.rs`、`access/auth.rs` | `workriver-serve` | Host/Origin 检查、嵌入的页面、登录会话与一次性码。`guard.rs` 改成唯一的鉴权入口 |
| `common/config/harness.rs` | `workriver-agents` | harness 表（种类、模型参数） |
| `cli/{client,parse,guide,display}.rs` | `workriver/src/cli/` | 客户端、解析器、内嵌指引。命令树重写 |
| `frontend/web/src/{ui,content,lib,i18n,theme.ts}` | 原样 | 基础组件、Markdown、选项、图、三种语言的框架 |
| `frontend/web/src/code/`、`attachments/`、`session/` | 原样，换读取接口 | 差分、提交、附件查看、登录 |
| `frontend/web/src/work/{Activity,Nodes,layout}.tsx`、`TaskDetail`、`Findings`、`GateForm` | `intents/` | workflow 图（React Flow）与任务详情，数据形状改成 intent / 分支线 / 任务 |
| `frontend/web/src/conversations/{Manager,Turns}.tsx`、`attention/` | `conversations/`、`attention/` | 对话与「等你」 |
| `skills/` 的结构（角色指引 + 每个情形一篇）和 `workriver guide` | 原样 | 内容按新模型重写：新增 teamlead 指引；manager 指引只留项目级的事 |

### 5.2 弃用

| 现有路径 | 为什么 |
|---|---|
| `workriver-core/src/records/`（`Body` 67 种事件、`State`、`prepare` / `apply`）、`workriver-data/`（事件表、重放）、`ports/` | 换成关系表 |
| `runtime/herdr/`、`runtime/composite.rs`、`workriver-core/src/screens/`、`server/terminals/`、前端 `agents/{Gate,TerminalView}.tsx`、`api/terminal.ts` | 没有 Herdr 和终端了 |
| `server/access/{caller,pins}.rs`、`docs/design/caller-identity.md` 的进程链规则、`runtime/acp/host/peer.rs`、`host.key` 握手 | 身份统一为令牌 |
| `runtime/follow.rs`、`ssh.rs` 的隧道与 `publish`、`machine_router`、`x-workriver-pid` | 传输换成一条管道；agent 的命令行不跨机器 |
| workspace、席位（`planning/projects.rs` 的 `Workspace` / `Seat` / manager 的启动与入座）、unit、模板库（`planning/templates.rs`、`server/planning/templates.rs`、前端 `Templates.tsx`） | 新模型里没有这些概念。模板库见主文档未决问题 |
| `server/app/`（`App` 及其 51 个字段、`poll`、`progress.rs`）、`server/conversations/questions.rs` 的 `hand` / `give` / `held` | 换成「没有回执的行 + 反应」 |
| `server/commands/`、`work/commands.rs`、前端 `commands/` | 页面上的「Run a command」不要了 |
| `workriver ask` 的临时 agent、`Thread`、讨论（`conversations/questions.rs`、`discussions.rs`） | 人直接和 teamlead 对话，不再需要一个代答的临时 agent |
| `server/machines/metrics/` | 本阶段不做机器负载；不是新模型的一部分 |
| `server/views/cache.rs` 的整库快照缓存、`/api/workspace` | 页面按视图读表 |
| 旧库的任何读取、迁移、兼容代码 | 用户已定 |

## 6. 审查检查项

每个实现任务的审查都对照这张表。它们是现有代码里已经出现过的问题。

| # | 检查项 | 现状里的数字 |
|---|---|---|
| 1 | 没有「什么都装」的结构体。一个结构体超过 10 个字段要在审查里说明理由。跨模块共享的状态只能是：库的句柄、一个 crate 自己的句柄 | `App` 有 51 个字段 |
| 2 | 能从库里读到的状态不在内存里另存一份。内存里只放连接、子进程句柄、订阅者 | `App.held`、`pending`、`idle_since`、`told`… |
| 3 | 锁：一份可变状态只有一个任务拥有，别人经通道请求。出现 `Mutex` 要在审查里说明为什么不能用所有权；不跨 `await` 持锁；不嵌套加锁 | `server/` 非测试代码 264 处 `.lock()` |
| 4 | 不轮询。等一件事就订阅它（变更通知、sidecar 的推送、子进程退出、EOF）。全系统允许的定时器只有四处，各在一个文件里：机器间连接重连的退避、sidecar 重连守护进程的退避、sidecar 关闭的截止时间、额度恢复的时刻 | 非测试代码 25 处 `sleep(`，另有 `nap()` |
| 5 | 测试里也不用 `sleep` 等状态：等通知或等条件 | 含测试共 205 处 |
| 6 | 依赖方向只有第 1 节的箭头。新加一条依赖是设计变更，不是实现细节 | |
| 7 | 写库只有 store 的那一个函数。别处出现 SQL 写语句即退回 | |
| 8 | 「你是谁」只在鉴权入口判断一次（令牌 → 主体）；每条路由和每个命令都先经 `authorize`；权限表之外没有「谁可以」的判断，没有路由白名单 | `App::user` 41 处调用 |
| 9 | 认识 harness 的代码只在 `workriver-agents/src/adapter/`（选 B 时是 `sidecar/` 里的 `adapter/`）；sidecar 协议之外没有第二条路通到 harness；认识 ssh 的只在 `workriver-link`（和 scan 的执行器） | |
| 10 | 不为防 agent 失控加上限、截断、预算。输入的大小上限只在协议读入处（防读爆内存） | |
| 11 | 不写旧数据的兼容；不为将来预留开关和扩展点；没有新旧两套机制并存（两种身份、两种传输、两种 sidecar、两种写库路径）；没有为了少改旧文件而保留的旧结构 | |
| 13 | worker 只经 `workriver agent start` 产生；任务的 `agent_id` 只能是 `agent` 表里的行 | |
| 12 | 界面文字都经 i18n 词典；三种语言同步 | |

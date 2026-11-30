# next（第 2 版）：agent 运行时

主文档是 [README.md](README.md)。本文定：进程和连接、sidecar 协议、sidecar 本体、
Claude 和 Codex 的接法、进程归属与残留清扫、身份、会话恢复、能力、命令。

Claude 的接法已定：**Rust sidecar 直连本机 `claude` 的双向 JSON 流**。依据是 N0 的实测
（真实订阅，`claude` 2.1.329 / 330 / 332）和对它的复核。下文凡写「实测」都指这两份报告；
没测到的单独标出。

## 1. 进程和连接

| 进程 | 数量 | 做什么 |
|---|---|---|
| 守护进程（`workriver node`，暂定名） | 每台机器一个 | 持有本机的库；执行规则；启动 sidecar；本机 API（HTTP，只听 `127.0.0.1`）。页面机器上另外开页面服务、发起同步 |
| sidecar（`workriver host`） | 每个 agent 一个 | 启动并持有 harness 进程；把 agent 的输出写进自己的日志文件；连守护进程。不碰库 |
| 命令行（`workriver …`） | 每次调用一个 | agent 和人都用它，走本机 API |

找守护进程只有一种方式：HTTP，要长连接的升级成 WebSocket，都带令牌，都从同一个入口进
（第 6 节）。

| 谁 | 怎么连 |
|---|---|
| 命令行、页面 | HTTP；页面另有变更流 |
| sidecar | `ws://127.0.0.1:<端口>/api/sidecar`，sidecar 主动连。指令下行，事件上行 |
| 页面机器（对别的机器） | 经 ssh 管道连到对方的 `/api/peer`（[code.md](code.md) 第 3 节） |
| agent ↔ sidecar | 子进程的标准输入输出 |

agent 的命令只到本机的守护进程，不跨机器。所以机器掉线时 team 照常干活。

## 2. sidecar 协议

守护进程和 harness 之间唯一的边界。守护进程、规则、对话、页面只认这套协议，不认任何
harness。WebSocket 上的 JSON-RPC。

| 方向 | 消息 |
|---|---|
| sidecar → 守护进程（每次连上） | `hello {agent, generation, session?, state, turn, pending, head, harness, version}` |
| 守护进程 → sidecar | `prompt {key, text}` · `cancel {turn}` · `answer {key, request, option \| answer}` · `read {after, limit}` · `request {request}` · `events {after}` · `close` |
| sidecar → 守护进程（通知） | `state {state, turn}` · `pending {added, settled}` · `turn_ended {turn, how, by_prompt?}` · `head {head}` · `notice {kind, text}` · `quota {until?}` · `compacted` · `closed {outcome}` |

- `prompt`、`answer` 带幂等键（消息的 `id`、回答的 `id`）。sidecar 先把「已接单」写进日志，
  再写给 harness，再记「已写出」。同一个键再来只回第一次的结果。接了单而没有「已写出」
  就断了的，回 `unknown`，不重写。
- `cancel` 带回合号；不是当前回合就回「那个回合已经结束」。
- `events {after}`：从日志的某个位置起，把 sidecar 自己的事件（审批的结算、回合的结束、
  关闭结果）再给一遍。守护进程重连后用它补上断开期间错过的，不靠内存。
- `notice`：没有请求可答的提示，例如分类器的单次拒绝。
- 这套协议有一组与语言无关的测试：一个脚本化的 harness 加对 sidecar 的黑盒检查，
  只经 WebSocket 和子进程管道，不链接 sidecar 的代码。

## 3. sidecar 本体

**拥有的状态**：实例目录 `<data>/agents/<id>/`，里面是独占锁、日志 `journal.jsonl`、
大的审批请求的正文文件。别无其它。

- **日志**：agent 的全部输出（文本、推理、工具调用和结果、审批请求、用量）按 workriver
  自己的事件写成一行一条。它不进库、不同步。页面看 agent 的输出就是读它
  （本机直接读，别的机器现取）。sidecar 不在时守护进程只读地打开它。首版不清理。
- **一个在途的提示，不排队**。等 agent 空闲再交付的消息留在库里（[chat.md](chat.md) 第 3.2 节）。
- **不做的**：审批的截断和按预算取消；对连接对端的进程检查；harness 的配置和计费核对；
  为防 agent 失控设的上限。

**状态**（sidecar 报，守护进程写进 `agent.state`）：

```mermaid
stateDiagram-v2
  [*] --> starting
  starting --> idle: harness 就绪
  idle --> working: 收到提示，或 harness 自己开始一个回合
  working --> idle: 回合结束
  working --> blocked: 有待答的审批
  idle --> blocked: 回合结束之后才来的审批
  blocked --> working: 审批结算，回合继续
  blocked --> idle: 审批结算，没有回合在进行
  idle --> lost: 守护进程与 sidecar 的连接断了
  working --> lost
  blocked --> lost
  lost --> idle: sidecar 重连，报当前状态
  lost --> stopped: 核实进程确实没了
  stopped --> starting: 恢复，代次加 1
  idle --> closed: 关闭
  stopped --> closed
```

**连接断了不等于进程死了。** 连接一断，守护进程把 agent 记为 `lost`，然后核实：实例的锁
还被持有、锁里记的进程（pid 加启动时间）还在 → 等它重连，什么也不做；锁空了或进程没了 →
`stopped`。只有到 `stopped` 才开新的一代，旧一代的令牌也是这时才作废。sidecar 一侧发现
连接断了就按退避重连，连上先发 `hello`。

## 4. Claude：Rust 直连

### 4.1 启动和握手

```
claude -p --input-format stream-json --output-format stream-json --verbose \
       --include-partial-messages --permission-prompt-tool stdio \
       --permission-mode <auto|…> --model <模型> [--resume <会话号>]
```

用用户安装的原版 `claude` 和用户自己的登录。sidecar 不碰凭据。设置来源用默认的全部
（用户、项目、本地），让 hooks、skills、MCP 和在终端里一样。

握手**能核什么、不能核什么**（实测）：

| | |
|---|---|
| 能核 | `initialize` 成功；`system/init` 里的版本号、模型、审批方式、会话号；能力清单里我们实际依赖的那一项（目前只有 `interrupt_receipt_v1`） |
| 不能核 | 是否支持 `can_use_tool` 回调、hook 和规则的 ask 会不会走宿主、分类器连续拒绝会不会退回确认、能不能恢复。能力清单的 21–23 项里没有一项说这些；`initialize` 的回应里也没有控制请求种类的清单 |
| 缺一种控制请求时 | 当场收到明确的错误（`Unsupported control request subtype`），不会出怪事。只用一个不存在的请求验证过 |

所以规则是：**握手只拒绝确定不行的（`initialize` 失败、缺 `interrupt_receipt_v1`），
其余靠行为测试（4.4）。不设版本号白名单**：内部版本只要接口兼容就能用。握手通过不代表
审批、取消、恢复可用，这一点写在机器页的显示里（「版本 X，未跑行为测试」）。

### 4.2 回合，以及 `result` 之后

`claude` 的一个 `result` 不等于「这个 agent 安静了」。实测：

1. 主回合的 `result` 之后还会来审批（后台子 agent 发的，实测晚了约 27 秒，带子 agent 的
   标识），宿主回答后它继续。
2. 之后 `claude` 会**自己开一个回合**并给出第二个 `result`，没有人发话。
3. 关输入的过程中还可能来一个零回合的空 `result`。

sidecar 的处理：

- 自己给每个提示记回合号。`turn_ended` 带 `by_prompt`：这个回合是哪条提示引起的；
  自发的回合为空。对话的「已读未回」只看由那条消息引起的回合。
- `result` 之后继续读流，永远准备好收审批。`idle` 时来审批 → `blocked`。
- 有后台任务的系统消息（`task_started`、`task_progress`、`task_notification`、
  `background_tasks_changed`）时，日志里记下，页面显示「后台还在干活」。
- 空 `result` 记进日志，不算回合。
- **取消以 `result` 为准**。中断的回执成功不等于回合被取消：实测有一次中断到达时回合已经
  写完，回执照样成功。sidecar 发中断后看回合实际怎么结束，再报 `turn_ended.how`。
  （2.1.330 上「进行中的回合被中断」没有测到有效样本，归入行为测试。）

没测到的：宿主在 `result` 之后不回答、或已关掉输入时，后台审批的结局。归入 N3 的验收。

### 4.3 审批，和分类器的两种拒绝

`can_use_tool` 回调带完整的工具输入、工具调用的标识、原因和原因的种类。sidecar 把原始请求
整条保留；摘要、原因、原因的种类（hook / 规则 / 分类器）、hook 的事件和来源、规则的来源、
子 agent 的标识进 `approval` 行（[inputs.md](inputs.md) 第 3 节）。

| 情况（实测，auto 方式） | 宿主收到 | workriver 怎么做 |
|---|---|---|
| hook 返回 ask | 回调，原因种类 `hook` | 审批卡 |
| 命中 `permissions.ask` | 回调，原因种类 `rule` | 审批卡 |
| 分类器拒绝，单次 | **没有回调**，只有一条 `system/permission_denied` 通知，带原因 | `notice`：显示在 agent 的输出里和频道的系统消息里。没有东西可答 |
| 分类器连续拒绝，第 3 次起 | 改为回调，原因种类 `classifier`，写明连续第几次 | 审批卡。计数跨回合 |

- 选项：允许、拒绝，加请求自己带的建议（例如「以后都允许这类」）。探针没有记录建议的内容，
  **审批卡的选项是否和终端里一样完整还没验收**，归入 N3。
- `AskUserQuestion`、计划确认这类结构化的提问：`shape = form`，回答按提问逐项带回。
- 「页面上允许这一次再重试」没有测，首版不做。人想放行就在线程里告诉 agent。
- 这些行为的样本限于所测的配置和三个版本；阈值是 3、何时清零都没有文档。行为测试守着它。

### 4.4 版本和行为测试

- sidecar 每次启动把 `system/init` 里的版本记进 `machine_harness.version`。
- `workriver harness check claude` 在本机跑一遍行为测试，通过后写 `checked_version`。
  测的是：审批回调（hook、规则各一次，允许和拒绝）、取消后继续、退出后按会话号恢复、
  主回合结束后的审批、标记到达工具子进程。它用真实的订阅，要花几个回合的额度，
  所以**由人触发，不自动跑**。
- `version` 和 `checked_version` 不同时，机器页显示「`claude` 已升级到 X，未跑行为测试」。
  不拦启动（用户定的：不事先判断能不能跑起来，失败如实报）。

### 4.5 环境、PATH、MCP 配置

- **PATH**：守护进程可能是经 ssh 起的，环境很瘦。实测 PATH 不全时，用户的 hooks
  （`uvx …`）报 127，多数用户 MCP 服务起不来。所以守护进程启动时取一次用户登录 shell 的
  完整 PATH（`$SHELL -lic 'printf %s "$PATH"'`），sidecar 把它交给 `claude`。取不到就用
  守护进程自己的，并在机器页显示「没取到登录 shell 的 PATH」。
- **环境**：用户的正常环境，去掉别的会话留下的变量（`CLAUDE*`、`WORKRIVER*`、
  人的命令行开关 `WORKRIVER_USER`），加上标记、agent 的令牌、本机 API 的地址。
- **MCP 配置**：经命令行参数传的 MCP 配置会出现在进程参数里，谁都看得到；里面可能有密钥。
  sidecar **不经命令行传 MCP 配置**，只用用户和项目自己的设置文件。以后确实要加时，
  写成只有本人可读的文件再传路径。
- 审批方式来自地点的 `approvals`。sidecar 自己不加分类器规则。

### 4.6 Codex

`codex app-server --listen stdio://`，原生 JSON-RPC。现有 `runtime/acp/codex/` 的翻译可作
素材。审批的选项按 Codex 给的原样提供；现有代码的回复只实现了简化的几种，完整的选项映射
（按命令、按文件改动、按权限三类）要在 N2 按 Codex 的 schema 写契约测试。

认识 harness 的代码只在 sidecar 的 `adapter/` 里，`claude/` 和 `codex/` 各一个，
实现同一个接口（启动、恢复、发话、中断、回答、读下一个事件、收尾）。

## 5. 进程归属和残留清扫

实测得到的边界：

| 进程 | 在不在 `claude` 的进程组里 | 关闭时怎么结束 |
|---|---|---|
| `claude` 自己 | 是（sidecar 把它起成组首） | 组信号 |
| `claude` 起的 MCP 服务 | 是 | 组信号 |
| 工具 shell 起的子进程（`nohup … &`、两次 fork） | **不是**。在自己的组里，父进程变成 1，`claude` 退出后留下 | 只能靠标记清扫 |

所以「持有组首」只保护 `claude` 和 MCP 服务这一段；其余全靠标记。

- **标记**：`WORKRIVER_AGENT=<agent>/<generation>/<tag>` 放进 `claude` 的环境。实测它到达
  工具 shell、MCP 服务、`nohup` 和两次 fork 的子进程。
- **关闭**：sidecar 用 `waitid` 加 `WNOWAIT` 观察组首而不回收，在回收前对组发信号，
  所以不会把信号发给被复用的组号。一个截止时间内：收尾 → TERM → KILL。
  （Rust 的这段没有被 N0 跑过，现有托管实现的测试覆盖它；N2 验收。）
- **清扫**：列出本账户下带本次启动标记的进程。**发每个信号前重新核对三样：进程的启动时间、
  账户、标记**，对不上就不发。N0 的探针没有做这一步，产品必须做。
- **读不到环境的进程**：macOS 不让别的进程读系统自带二进制（`/bin/sleep`、`/bin/sh` 等）
  的环境。实测子进程全是 `/bin/sleep` 时清扫一个也没找到。规则：**读不到要当成「无法核实」，
  不能当成「没有标记」。** 关闭结果分三类列出：已结束、还活着、无法核实。
  无法核实的不发信号，在页面的残留进程列表里标出，由人处理。
- 清掉环境的进程找不到。这是已知的限制。
- 旧一代的清扫不碰新一代（标记里有代次；实测成立）。
- 守护进程随时可列出标记属于已关闭或未知 agent 的进程。结束它们只有人能做
  （[inputs.md](inputs.md) 第 4 节的 `sweep`）。
- Linux 上读 `/proc/<pid>/environ`。没有实测过，N5 用远端机器验收。

## 6. 身份

### 6.1 一套令牌，一个入口

守护进程的 HTTP 入口做三件事，只在这一处做：**令牌 → 主体 → `authorize(主体, 动作, 目标)`**。

| 主体 | 令牌从哪来 | 绑定什么 | 怎么带 |
|---|---|---|---|
| 人（页面） | 登录时签发 | 人 | cookie |
| 人（命令行） | 守护进程首次启动时生成，存在数据目录里 | 人 | 环境里有 `WORKRIVER_USER=1` 时命令行才读它 |
| agent | workriver 启动它时签发 | agent 的 `id`、角色、项目、intent、代次 | sidecar 放进它的环境（`WORKRIVER_TOKEN`） |
| sidecar | 启动它时签发 | agent 的 `id`、代次；只能用 `/api/sidecar` | 环境 |
| 对端（`workriver link`） | 守护进程首次启动时生成，存在数据目录里 | 「经 ssh 进来的另一台机器」；只能用 `/api/peer` | `workriver link` 读文件 |
| 反应 | 不经入口 | 本机的 workriver 自己（[README.md](README.md) 第 5 节） | — |

- 令牌是 32 字节随机数，在本机的 `token` 表里，不同步，不进输出和日志。
- agent 换代或关闭，它和它的 sidecar 的令牌作废。旧令牌被拒绝并说明原因，不会被当成别人。
- **命令行按环境里明确给的凭据认证，失败就拒绝，不回退**：有 `WORKRIVER_TOKEN` 就只用它；
  它被拒了也不去读人的令牌。sidecar 启动 harness 时清掉 `WORKRIVER_USER`。
- 防的是弄错。不防同一账户下的进程互读环境变量或令牌文件。

### 6.2 机器之间

机器之间不交换密钥。信任来自两样：能 ssh 进那台机器（那是用户自己的账户），和记录里
写着谁是页面机器。

| 步骤 | 谁做什么 |
|---|---|
| 每台机器第一次运行 | 生成自己的 `machine_id`，存在 `meta` |
| 登记机器 B（人在页面机器 A 上） | A 执行 `ssh <B> workriver link`。B 上的 `workriver link` 用 B 本机的对端令牌连 B 的守护进程（没在跑就拉起来）。B 在 `hello` 里报自己的 `machine_id` 和版本。B 还没有页面机器的记录：A 说「我是页面机器 A」，B 开始接收 A 的项目流，其中的 `hub` 行就是 B 的记录 |
| 以后每次连接 | A 在 `hello` 里报自己的 `machine_id`。B 核对它等于自己记录的页面机器，不等就拒绝并说明（防的是连错机器、连错数据目录） |
| 正常交接后 B 连 C | C 记录的还是 A。C 只收 B 转来的、接着 C 自己进度的项目流；其中出现「交给 B」那一包后，C 的记录变成 B（[data.md](data.md) 第 6.1 节） |
| 应急启用后 B 连 C | 同上，凭的是 `emergency` 那一包 |
| 移除机器 | 页面机器在项目流里把它标为 `removed`，关掉到它的连接，不再连它 |

「另一台机器能做什么」不是一张路由白名单：是权限表里「对端」这个主体的一行——只有同步和
现取，而且只有记录里的页面机器能推项目流。

## 7. 会话恢复

### 7.1 什么会让会话断

| 情况 | 守护进程怎么知道 | 做什么 |
|---|---|---|
| sidecar 或 harness 进程没了 | 连接断 → `lost` → 核实 → `stopped` | 按 7.2 |
| 守护进程自己重启 | sidecar 重连，`hello` 加 `events` 补齐 | agent 不断 |
| 机器重启 | 启动时每个该在的 agent 都是 `stopped` | 按 7.2 |
| 上下文被压缩 | sidecar 的 `compacted` | 在它的频道里发一条系统消息 @它：「上下文刚被压缩，运行 `workriver brief`」 |
| 额度用完 | sidecar 的 `quota` | 写 `machine_harness.quota`；频道里发系统消息；agent 留着，不换 harness |

### 7.2 恢复

1. 先试 harness 自己的恢复：新的一代，用 `agent.session` 恢复原会话（实测 Claude 可行）。
   成功后发一条提示让它运行 `workriver brief` 核对现状。
2. 恢复不了就开新会话，第一条提示是机制指引加 `workriver brief` 的输出。

- manager 和 teamlead 自动恢复。worker 不自动：teamlead 看到它 `stopped`，自己决定
  `workriver agent resume <id>`，或者起一个新 worker 并 `workriver task assign <任务> <agent>`
  把还在 `doing` 的任务交给它（任务的状态不变，`agent_id` 换人）。
- 页面上人也可以恢复或关闭（[inputs.md](inputs.md) 第 4 节）。
- manager 的工作目录：项目在页面机器上有登记的地点就用它；没有就用
  `<data>/projects/<项目 id>/`（一个空目录）。后一种情况不能合并，也没有可恢复的旧会话，
  总是开新会话。

### 7.3 守护进程启动时的补偿

启动时按库里的状态核对实际的进程，补上停机期间没做完的：

- `team.starting` 而没有活着的 teamlead → 重新启动；
- intent 已放弃而 team 的 agent 还活着 → 关闭；
- 还没有结果的输入、还没交付的消息 → 按 [data.md](data.md) 第 5.4 节的顺序处理；
- 库里是运行中而进程不在的 agent → `stopped`。

### 7.4 `workriver brief`

只读库，按调用者的角色输出接手要知道的一切。新会话不需要旧会话的任何记忆。

| 角色 | 内容 |
|---|---|
| teamlead | intent 的目标和委派说明；接替或分出时前一个 intent 的 handoff；每条分支线的状态和 handoff；每个任务的状态、做它的 agent、交付说明；未决定的 finding；等人的 gate、未答的审批；自己 team 里每个 agent 的状态；intent 频道和各线程里 @ 过它而它没回的消息、最近的消息；最近的 `note` |
| manager | 每个 intent 的状态、地点、机器是否在线；合并请求和处理情况；未完成的 `todo`；等人的事；每台机器的 harness 和额度；项目频道里最近的消息和没回的 @ |
| worker | 自己的任务全文、它依赖的任务的交付说明、任务线程的全部消息。盲审时只有这些 |

### 7.5 待办的核对，和规则的入口

- 页面服务正常停止或交给别的机器前，守护进程在项目频道里 @manager：「页面服务要停了，
  把没做完的事记成 `todo`，做完回复」。manager 回复后（或人确认不等）才继续。
- 长期规则本阶段不建表。规则的读写只在一处说明：manager 机制指引的 `rules` 一节
  （「用本机的 memriver 读写；委派时把相关规则抄进 `intent.brief`」）。代码里没有规则的读写。

## 8. 能力和地点

| 记什么 | 在哪 | 谁写、什么时候 |
|---|---|---|
| 装了哪些 harness 及版本 | `machine_harness` | 机器自己探测：守护进程启动时，和 `workriver harness probe` |
| 额度是否用完、恢复时间 | `machine_harness` | 运行中遇到限制时记。只有最近一次 |
| 审批方式 | `site.approvals` | 人登记地点时设 |

- **委派前现查**：`workriver intent delegate` 时，页面机器问地点所在的机器：目录在不在、
  是不是这个项目的检出。结果当场显示，不存。确定不是检出 → 拒绝委派并说明；机器掉线查不了
  → 照常委派，team 到时候启动失败就如实记在 `team.fail_reason`。
- **不拿能力做拦截**：没装某个 harness、额度用完，委派和启动都不拦，只显示。启动失败如实报。
- **模型只记录和显示**：任务交付时记下做它的 agent 的 harness 和模型。任务详情和合并请求上
  显示「实现：claude / opus；审查：codex」。产品不检查审查是否换了厂商。

## 9. 命令

manager、teamlead、worker 用同一套，不知道底下是什么 harness。命令只认完整的 ID。

```
workriver brief
workriver chat post (--project ID | --intent ID | --task ID) --text …
workriver chat read (--project ID | --intent ID | --task ID) [--before POS] [--limit N]
workriver intent add | edit | rank | delegate | retry | abandon | supersede | split | done   # manager、人
workriver line add | edit | close --handoff-file F | drop
workriver task add | edit | assign | start | deliver --note … | drop | show | list
workriver finding decide ID accept|reject|defer --note …
workriver merge request LINE --branch B --sha S --handoff-file F | withdraw ID          # teamlead
workriver merge queue | done ID --sha S | return ID --note …                            # manager
workriver agent start NAME --harness H [--model M] [--dir D] [--task ID]                # teamlead
workriver agent status | read | cancel | close | resume | list
workriver note …        workriver todo …        workriver attachment add | get
workriver machine add | route | remove          workriver site add | remove             # 人；site add 还有 manager
workriver harness probe | check                 workriver hub handover | enable --emergency   # 人
```

- **worker 只有一种来路**：teamlead 用 `workriver agent start`。harness 自带的子 agent、
  自己起的进程都不是 worker：任务不能交给它们，它们没有令牌。
- 给 agent 发话没有单独的命令：在任务线程或频道里 @ 它。
- teamlead 由守护进程在收到委派时启动；manager 由页面机器的守护进程随页面服务启动和停止，
  每个项目一个，常驻。
- workriver 内置的指引只教机制（这些命令、任务、线程、交付）。流程怎么走来自项目自己的
  规则，由 manager 写进委派说明。

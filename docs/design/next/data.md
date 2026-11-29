# next：表、归属、同步、接管

主文档是 [README.md](README.md)。本文定：每张表、谁能写、编号、变更记录、同步协议、
页面机器的接管。词的含义见主文档的概念表。

## 1. 归属：两类，一条写入规则

每台机器一个 SQLite 文件。每张同步表的每一行有三列公共列：

| 列 | 含义 |
|---|---|
| `id` | 主键，UUIDv7，文本。全局唯一，不需要机器之间协调 |
| `owner` | 归属机器的 `id`。只有这台机器能写这一行 |
| `rev` | 行版本。归属机器每写一次加 1 |

外加 `created_at`、`updated_at`（UTC，RFC 3339 文本）。

表分两类，区别只在「归属会不会变」：

| 类 | 归属 | 表 |
|---|---|---|
| **项目级** | 当前页面机器。接管时整体转给新的页面机器（第 6 节） | `machine` `project` `site` `intent` `todo` `merge` |
| **本机级** | 写入它的机器，永远不变 | 其余所有同步表 |

本机级里有三种来源，规则相同，只是「哪台机器写」不同：

- team 所在机器写的：`team` `line` `task` `task_dep` `evidence` `finding` `commit_link`
  `merge_request` `chore` `note`。
- agent 所在机器写的：`agent` `approval` `machine_harness` `site_probe`。
- 谁写谁有、只插入不修改的：`message` `decision` `receipt` `attachment` `hub`。

**唯一的写入规则**（存储层一个函数，没有第二条写入路径）：

1. 本机写：`owner` 必须是本机，否则拒绝。同一事务里改行、`rev` 加 1、追加一条变更记录。
2. 同步接收：只接受 `owner` 等于发送方的行（接管转移见第 6 节，是唯一例外）。

后果要先说清：**人在页面机器上的输入不能直接改 team 的行**。它写成页面机器自己的行
（`message`、`decision`），同步过去，team 所在机器照它改自己的行，再写一条 `receipt`
同步回来。见第 5 节。

不用 SQL 外键约束跨归属的引用：被引用的行可能还没同步到。引用是否有效，由归属机器在写入时
按业务规则检查。

## 2. 编号

- 主键：UUIDv7（`uuid` crate）。选它不选雪花：雪花要给每台机器分一个互不相同的机器号，
  这本身要协调，两台机器各自起步时会撞；UUIDv7 不用。
- 给人看的编号在所属对象内计数，由归属机器在写入事务里取 `max + 1`：

| 对象 | 列 | 计数范围 | 谁分配 | 显示 |
|---|---|---|---|---|
| 项目 | `key` | 全局，人起的短名 | 页面机器 | `wr` |
| intent | `no` | 项目内 | 页面机器 | `i12` |
| 分支线 | `no` | intent 内 | team 机器 | `i12/L2`（页面上通常显示分支名） |
| 任务 | `no` | intent 内 | team 机器 | `i12#7` |
| finding | `no` | 所属审查任务内 | team 机器 | `i12#7:P2-1` |
| agent | `name` | 人或上级 agent 起的名，同一 intent 内不重复 | agent 所在机器 | `i12/reviewer-a` |

- 任务按 intent 计数，不按分支线计数：分支线不是面向人的概念，`i12#7` 比 `i12/L2#3` 短，
  也不会因任务换线而变号。
- 跨项目时写全：`wr/i12#7`。命令行在登记过的目录里运行时可以省略项目。
- 提交信息的 `Task:` 尾注写 `Task: i12#7`（提交在项目自己的仓库里，项目不用写）。
- 消息、决定、回执没有给人看的编号：它们由两台机器各自写，无法在一个范围里连续计数。
  命令行用 `id` 的前 8 位指代。

## 3. 表

类型省略处均为 `TEXT`。`?` 表示可空。公共列（`id owner rev created_at updated_at`）不重复写。

### 3.1 项目级（归当前页面机器）

**`machine`** 一台机器。

| 列 | 说明 |
|---|---|
| `name` | 短名，页面上显示，唯一 |
| `ssh?` | 页面机器连它用的 ssh 目标（`~/.ssh/config` 里的名字）。页面机器自己为空 |
| `state` | `active` / `removed` |

**`project`**

| 列 | 说明 |
|---|---|
| `key` | 短名，唯一 |
| `title` | |
| `state` | `open` / `archived` |
| `merge_confirm` | `human`（默认：合并前要人确认）/ `manager` |
| `staffing` | 模型分工，JSON（见 [runtime.md](runtime.md) 第 7 节） |

**`site`** 地点：项目在某台机器上的检出。

| 列 | 说明 |
|---|---|
| `project_id` `machine_id` `dir` | 三者唯一 |
| `state` | `registered` / `removed` |
| `push` | `none`（默认）/ `branch`（可推自己的分支）/ `any` |
| `approvals` | `ask`（默认）/ `auto`：启动 agent 时交给 harness 的审批方式 |
| `note?` | 人写的说明（例如「这台只有 Codex」） |

**`intent`** 项目一侧的那一半。执行一侧在 `team`。

| 列 | 说明 |
|---|---|
| `project_id` `no` | |
| `title` `goal` | |
| `state` | `draft` / `delegated` / `done` / `abandoned` |
| `rank` INTEGER | 项目内的优先顺序 |
| `site_id?` | 委派到的地点；委派后不改 |
| `brief?` | 委派说明，含 manager 抄进去的工作规则 |
| `supersedes?` | 接替的 intent |
| `split_from?` | 从哪个 intent 分出 |
| `close_note?` | 完成或放弃时的说明 |

**`todo`** 项目下悬而未决的事（manager 的交接靠它）。

| 列 | 说明 |
|---|---|
| `project_id` `intent_id?` | |
| `text` | |
| `state` | `open` / `done` |
| `by` | `human` / `manager` |

**`merge`** manager 对一条合并请求的处理。

| 列 | 说明 |
|---|---|
| `request_id` | `merge_request.id`，唯一 |
| `project_id` `rank` INTEGER | 项目内的合并顺序 |
| `state` | `queued` / `merged` / `returned` |
| `merged_sha?` `note?` | 退回时 `note` 写冲突或原因 |
| `decision_id?` | `merge_confirm = human` 时人的确认 |

### 3.2 team 所在机器写的

**`team`** intent 执行一侧的那一半。一个 intent 至多一行。

| 列 | 说明 |
|---|---|
| `intent_id` | 唯一 |
| `site_id` | |
| `state` | `starting` / `working` / `finished` / `stopped` |
| `lead_agent_id?` | 当前的 teamlead |
| `handoff?` | intent 结束的 handoff，即给 manager 的汇总。`finished` 时必填 |

**`line`** 分支线。

| 列 | 说明 |
|---|---|
| `intent_id` `no` | |
| `title` | |
| `branch?` `base?` `worktree?` | 不产出代码的线三者为空 |
| `state` | `open` / `merge_requested` / `merged` / `dropped` |
| `review_cap` INTEGER | 审查轮数上限，默认 3 |
| `handoff?` | 提合并请求或结束时必填 |

**`task`**

| 列 | 说明 |
|---|---|
| `intent_id` `no` | |
| `line_id?` | 不属于任何线的任务（调研、整件 intent 的 gate）为空 |
| `kind` | `implement` / `review` / `gate` / `research` |
| `title` `text` | |
| `state` | `todo` / `doing` / `delivered` / `dropped`；gate：`todo` / `waiting` / `answered` |
| `agent_id?` | 做它的 agent；gate 为空 |
| `blind` INTEGER | 盲审 |
| `reviews?` | 审查任务审的是哪个任务 |
| `cause?` | 由哪条 finding 引出 |
| `output?` | 交付说明 |
| `handoff?` | 交付时必填 |
| `result?` | gate 的结果：`pass` / `fail` |

**`task_dep`**（`task_id`, `after_id`）任务的先后。

**`evidence`**（`task_id`, `command`, `result`, `attachment_id?`）

**`finding`**

| 列 | 说明 |
|---|---|
| `task_id` `no` | 所属审查任务 |
| `level` | `P1` / `P2` / `P3` |
| `text` | |
| `state` | `open` / `accepted` / `rejected` / `deferred` |
| `decided_by?` `decided_note?` | agent 的 `id`，或 `human` |
| `fix_task_id?` | 接受后引出的任务 |

**`commit_link`**（`task_id`, `sha`, `subject`）由 `Task:` 尾注扫描得到。

**`merge_request`**

| 列 | 说明 |
|---|---|
| `line_id` `intent_id` | |
| `head_sha` | |
| `source` | 分支从哪里取：`remote:<名>/<分支>`，或 `site:<site_id>:<分支>` |
| `state` | `requested` / `merged` / `returned` / `withdrawn` |

**`chore`**（`intent_id`, `text`, `state` `open`/`done`）agent 请人做、不挡任何人的事。

**`note`**（`intent_id`, `task_id?`, `agent_id`, `text`）进度记录。新会话接手时读它。

### 3.3 agent 所在机器写的

**`agent`**

| 列 | 说明 |
|---|---|
| `project_id` `intent_id?` | manager 的 `intent_id` 为空 |
| `role` | `manager` / `teamlead` / `worker` |
| `name` | |
| `harness` `model?` | |
| `dir` | 工作目录 |
| `session?` | harness 自己的会话编号，恢复时用 |
| `generation` INTEGER | 每次启动或恢复加 1 |
| `state` | `starting` / `idle` / `working` / `blocked` / `stopped` / `closed` |
| `state_since` | |
| `started_by` | agent 的 `id`，或 `human` |
| `close_outcome?` | 关闭结果，JSON（含没能结束的进程） |

**`approval`** 一条审批请求的摘要。整条请求在 sidecar 的文件里，查看时现取。

| 列 | 说明 |
|---|---|
| `agent_id` `key` | `key` 是 sidecar 日志里的序号 |
| `kind` `summary` | |
| `options` | harness 给的选项，JSON |
| `state` | `pending` / `answered` / `settled` |
| `decision_id?` | 人的回答 |
| `settled_how?` | `delivered` / `refused: <原因>` / `gone` |

**`machine_harness`**（`machine_id`, `harness`, `version`, `ready`, `quota`, `quota_until?`）
本机装了哪些 harness、是否已登录、额度是否用完。能力天然是「每台机器」的，页面上在该机器的
每个地点处显示。

**`site_probe`**（`site_id`, `dir_ok`, `git_ok`, `probed_at`）地点的目录还在不在。

### 3.4 只插入的

**`message`**

| 列 | 说明 |
|---|---|
| `project_id` `intent_id?` | `intent_id` 为空是与 manager 的对话，否则是与该 intent 的 team 的对话 |
| `from` | `human`，或 agent 的 `id` |
| `to?` | 指定收件 agent。为空时：人写的发给该对话的 manager 或 teamlead；agent 写的发给人 |
| `text` `reply_to?` | |
| `choice?` | 问题的选项，JSON（沿用现有的 A2UI 子集） |

**`decision`** 人（或 manager）对别的机器上的行做的决定。

| 列 | 说明 |
|---|---|
| `kind` | `gate` / `finding` / `approval` / `chore` / `merge_ok` / `message_choice` / `cancel`（停止 agent 的当前回合）/ `withdraw`（撤回一条还没有回执的输入） |
| `target_id` | 被决定的行 |
| `choice` `text?` | |
| `by` | `human`，或 agent 的 `id` |

**`receipt`** 目标机器对一条 `message` 或 `decision` 的回执。

| 列 | 说明 |
|---|---|
| `target_id` | `message.id` 或 `decision.id` |
| `state` | `delivered`（已交给 agent）/ `applied`（已照做）/ `refused` |
| `reason?` | |

**`attachment`**（`sha256`, `name`, `mime`, `size`, `about_table`, `about_id`）
只同步这一行。文件本身留在 `owner` 机器的 `<data>/files/<sha256>`。

**`hub`**（`epoch` INTEGER, `machine_id`, `forced` INTEGER）每次接管插入一行。`epoch` 最大的
那一行说明谁是页面机器。

### 3.5 不同步的本机表

| 表 | 内容 |
|---|---|
| `meta` | `machine_id`、`schema_version` |
| `change` | 变更记录（第 4 节） |
| `sync_cursor` | （`peer`，`got`）：已收到对方变更记录的哪个序号 |
| `token` | （`token`，`kind`，`subject`，`generation?`，`revoked`）：人、agent、sidecar、别的机器的令牌（[runtime.md](runtime.md) 第 4 节） |
| `orphan` | 接管后被拒收的项目级改动（第 6 节） |

## 4. 变更记录

```
change(seq INTEGER PRIMARY KEY AUTOINCREMENT,   -- 本机序号
       origin, origin_seq,                     -- 哪台机器写的、它那边的序号；唯一
       at, actor,                              -- 时间；'human' 或 agent 的 id 或 'workriver'
       tbl, row_id, rev,
       op,                                     -- 'insert' / 'update'
       cols)                                   -- JSON：insert 是整行，update 是改了的列的新值
```

- 只追加。本机写入和同步接收都在改行的同一事务里追加一条。
- 它有两个用处：同步取增量；页面显示「这一行怎么变成这样」。
- **它不是真源**。页面和业务规则只读各张表。变更记录丢了或对不上时，对方整表重发
  （`sync.snapshot`），游标重置。
- `seq` 是每台机器自己的日志位置，不是全局编号，不出现在任何给人看的地方。

## 5. 同步

### 5.1 谁和谁同步

页面机器和每台其它机器之间各一条连接（传输见 [code.md](code.md) 第 4 节）。连接的两端各自把
**自己归属的**变更记录发给对方。没有转发：机器 B 的行只从 B 来。

所以：项目级的行到达每台机器；team 的行到达页面机器；B 的 team 的行不到 C。C 不需要它们。
新的页面机器接管后直接向每台机器要它们自己的行（第 6 节）。

### 5.2 协议

连接上先 `hello`（带机器的令牌），然后双向各自拉取。都是连接（WebSocket）里的 JSON-RPC 消息。

| 方法 | 内容 |
|---|---|
| `hello {machine, schema, app, hub_epoch, hub_machine}` | 双方各发一次 |
| `sync.pull {after, limit}` → `{entries, head}` | 取对方 `origin` 等于对方自己、`origin_seq > after` 的变更记录，按序 |
| `sync.head {head}`（通知） | 自己有新的变更记录时推给对方；对方据此再拉。没有定时拉取 |
| `sync.snapshot {tbl}` → 分页的整行 | 变更记录对不上时的重发 |

**先对版本**：`hello` 里的 `schema` 不相等，双方都不同步、不现取，连接标为「版本不一致」，
页面在该机器和它的 intent 上显示「版本不一致：本机 N，对方 M」。升级后重连即恢复。

**接收一批**（一个事务）：逐条按序

1. 检查归属：`insert` 的 `owner`、`update` 的现有行的 `owner` 等于发送方。不等则整批拒绝，
   连接标为「归属错误」并在页面显示（这是程序错误，不是正常情况）。
2. 本地 `rev` 不小于这条的 `rev`：跳过（重复）。
3. 写行，追加变更记录（`origin` 保持发送方）。
4. 最后更新 `sync_cursor.got`。

同一事务提交后，本机按收到的变更触发反应（[code.md](code.md) 第 3 节），例如收到委派给本机的
intent 就启动 teamlead。

**断线**：没有单独的待发队列。没发出去的就是「对方游标之后的变更记录」，本来就在库里。
重连后对方从游标接着拉。重复由 `rev` 挡掉。

### 5.3 人的输入怎样到达 team 所在机器

```mermaid
sequenceDiagram
  participant P as 页面（页面机器）
  participant H as 页面机器的库
  participant T as team 机器的库
  participant A as teamlead / worker
  P->>H: 写 message 或 decision（owner = 页面机器）
  Note over P: 页面显示「未送达」
  H-->>T: 同步
  T->>A: 反应：交给 agent / 照决定改自己的行
  T->>T: 写 receipt（owner = team 机器）
  T-->>H: 同步
  Note over P: 「未送达」消失
```

- 「未送达」就是：这条 `message` 或 `decision` 还没有 `receipt`。不另存状态。
- team 所在机器掉线时，页面在该行旁显示「未送达：〈机器〉掉线」。连上后自动送达，人不用重发。
- 人可以撤回一条还没有回执的输入：写一条 `decision`（`kind = withdraw`，指向它）。目标机器
  先收到撤回就不执行；已执行则回执照常，撤回无效并显示。
- `receipt.state = refused` 时页面显示原因（例如：gate 已被另一条决定回答、审批请求已被
  harness 收回、intent 已放弃）。
- team 在页面机器本机时走同一条路，只是不经过同步：写 `decision`，本机反应，写 `receipt`。

### 5.4 不随行同步的东西

| 东西 | 在哪 | 怎么看 |
|---|---|---|
| 代码差分 | 地点所在机器的仓库 | 页面机器用 `workriver-scan` 的 ssh 执行器到那台机器现算（现有做法） |
| 附件文件 | `attachment.owner` 机器 | 经连接现取（`fetch.blob`）；agent 用 `workriver attachment get` |
| agent 的对话日志、整条审批请求 | agent 所在机器的 sidecar 目录 | 经连接现取（`fetch.journal`、`fetch.approval`），打开时订阅更新 |

对方掉线时这三样看不了，页面在原位置显示「〈机器〉掉线，暂时看不到」。

## 6. 页面机器的接管

`hub` 表里 `epoch` 最大的一行说明谁是页面机器。只有它开页面服务、跑 manager、写项目级的行。

### 6.1 正常接管（旧页面机器 A 连得上）

人在新机器 B 上执行 `workriver hub take`（只有人能做）。

1. B 连 A，对版本。
2. A 让每个项目的 manager 核对待办：未完成的事都已记成 `todo`（[runtime.md](runtime.md)
   第 6 节）。manager 答复后，或人在 B 上确认不等后，A 关闭 manager 和页面服务。
3. A 把剩余的变更发完，回答 `handover.done {head}`。此后 A 不再写项目级的行。
4. B 插入 `hub`（`epoch + 1`），把所有项目级的行的 `owner` 改成 B（每行 `rev` 加 1，
   各有变更记录），启动页面服务和 manager。
5. B 逐台连接其它机器，取它们自己的行（B 之前没有的 team 的行从头取）。
6. 其它机器收到新的 `hub` 行后，只接受 B 发来的项目级的行。

没有登记目录在 B 上的项目：照常显示和对话，标为「本机没有检出，不能合并」。

### 6.2 强制接管（A 连不上）

`workriver hub take --force`。B 先列出「A 最后一次同步是什么时候」，人确认后执行上面的
第 4 到 6 步。B 没收到的 A 的项目级改动，此刻不在 B 上。

### 6.3 旧页面机器回来

A 连上时 `hello` 里的 `hub_epoch` 比对方小：

1. A 停止页面服务和 manager，不再写项目级的行，页面（若有人开着）显示
   「〈B〉已接管，请到那里操作」。
2. A 上「B 没收到过的项目级改动」不再生效：B 不接受它们，把每条存进 `orphan`，页面列出
   「接管前未同步的改动」，由人或 manager 逐条照着重做或丢弃。不自动合并。
3. A 归属的本机级的行（它上面的 team、agent、它写的消息和决定）照常同步，不受影响。
4. A 接收 B 的项目级的行，覆盖本地（`owner` 已是 B）。

### 6.4 两边都接管了

两台机器在互相连不上时各自强制接管，会各有一行 `hub`，`epoch` 相同。连上后按
（`epoch`，`created_at`，`machine_id`）比较，大的赢；输的一方按 6.3 处理，它接管期间的
项目级改动进赢方的 `orphan`。

这期间两边可能给不同的 intent 分了同一个 `no`。赢方保留；`orphan` 里的那条重做时会得到
新的 `no`。已经委派出去、team 已经在做的那件：它的 `intent` 行进了 `orphan`，team 的行还在。
页面把它列为「没有项目级记录的 team」，人选择：重做这条 intent（沿用同一个 `id`，team 接上），
或放弃（team 收到放弃后停）。

# next（第 2 版）：表、归属、同步、页面机器的交接

主文档是 [README.md](README.md)。本文定：谁能写哪一行、ID、每张表、变更集和同步、
页面机器的交接与应急启用。对话的表在 [chat.md](chat.md)，人的输入（gate、审批）在
[inputs.md](inputs.md)。

## 1. 归属：两种流

每台机器一个 SQLite 文件。每张同步表的每一行有一列 `owner`，只有两种取值：

| `owner` | 谁能写 | 这些行组成的流 |
|---|---|---|
| `hub` | 当前的页面机器，代表人和 manager 写 | **项目流**，记作 P。全系统只有一条 |
| 一台机器的 `id` | 那台机器，永远不变 | **机器流**，记作 M〈机器〉。每台机器一条 |

- 项目流里有：项目、地点、intent、合并处理这些项目级的行；人写的一切（频道里的话、
  gate 的回答、审批的回答、对 agent 的操作）；manager 写的一切。
- 机器流里有：这台机器上的 team、分支线、任务、agent、审批请求，这台机器上的 agent 说的话，
  以及这台机器对人的输入的处理结果。
- 页面机器换了，项目流换一台机器接着写（第 6 节）。行不改 `owner`，没有「转移归属」这一步。
- 一次写入事务只写一条流的行。存储层的写入函数要调用者指明流，提交前按第 4.3 节的规则
  核对；不符合就整个事务回滚。需要两条流都写的事拆成两次写入，后一次由前一次的变更触发。

不用 SQL 外键约束不同流之间的引用：被引用的行可能还没到。引用是否有效由写入方在写入时检查。

## 2. ID 和显示编号

- 主键：UUIDv7，文本，由写入的机器生成。同一台机器生成的 ID 单调递增
  （生成器保证不小于它见过的最大 ID）。
- **命令行和 API 只认完整 ID。** 不做前缀简写，不解析 `i12#7` 这类写法。
- 显示编号只是页面的显示方式：intent 在项目内计数（`no`，页面机器分配），任务在 intent 内
  计数（`no`，team 所在机器分配），finding 在所属审查任务内计数。页面显示成 `i12`、`i12#7`、
  `P2-1`。每个对象在页面上可以复制 ID。
- 人在输入框里引用任务或 agent：像 @ 一样选中，消息正文里存的是 ID（[chat.md](chat.md)
  第 2 节）。
- 给 agent 的通知和列表同时带 ID 和显示编号，例如 `0192f3a1-…（i12#7 修登录超时）`。
- 提交信息的尾注写 ID：`Task: 0192f3a1-…`。

## 3. 表

每张同步表都有 `id`、`owner`、`created_at`、`updated_at`（UTC，RFC 3339），下面不重复。
同步表的行不删除：结束用状态表示。类型省略处为 `TEXT`，`?` 表示可空。

### 3.1 项目流（`owner = hub`）

**`hub`** 谁是页面机器。只插入；最新一行有效。

| 列 | 说明 |
|---|---|
| `machine_id` | |
| `how` | `first` / `handover`（正常交接）/ `emergency`（应急启用） |

**`machine`**（`name`，`state`：`active` / `removed`）一台机器。连它用的 ssh 目标不在这里：
它因「从哪台机器连」而不同，存在本机的 `route` 表里（3.4）。

**`project`**（`title`，`state`：`open` / `archived`）

**`site`** 地点：项目在某台机器上的检出。

| 列 | 说明 |
|---|---|
| `project_id` `machine_id` `dir` | 三者唯一 |
| `approvals` | 审批方式，登记时由人设：`ask` / `auto`。启动 agent 时交给 harness |
| `state` | `registered` / `removed` |

目录还在不在、是不是这个项目的检出，不存：委派前现查（[runtime.md](runtime.md) 第 8 节）。

**`intent`** 项目一侧的那一半。执行一侧在 `team`。

| 列 | 说明 |
|---|---|
| `project_id` `no` | |
| `title` `goal` | |
| `state` | `draft` / `delegated` / `done` / `abandoned` |
| `rank` INTEGER | 项目内的优先顺序 |
| `site_id?` | 委派到的地点；委派后不改 |
| `brief?` | 委派说明。项目自己的工作规则由 manager 抄进这里 |
| `supersedes?` `split_from?` | 接替的 / 分出自的 intent |
| `start_try` INTEGER | 人或 manager 要求「重试启动 team」时加 1 |
| `close_note?` | 完成或放弃时的说明 |

**`todo`**（`project_id`，`intent_id?`，`text`，`state`：`open` / `done`）项目下悬而未决的事。
manager 的交接靠它。

**`merge`** manager 对一条合并请求的处理。

| 列 | 说明 |
|---|---|
| `request_id` | `merge_request.id`，唯一 |
| `request_sha` | 处理时看到的请求里的提交号 |
| `rank` INTEGER | 项目内的合并顺序 |
| `state` | `queued` / `merged` / `returned` |
| `merged_sha?` `note?` | 退回时 `note` 写原因 |

项目流里还有：人和 manager 的消息、项目频道的排序、已读位置（[chat.md](chat.md)）；
`gate_answer`、`approval_answer`、`agent_order`（[inputs.md](inputs.md)）。

### 3.2 机器流（`owner` = team 或 agent 所在的机器）

**`team`** intent 执行一侧的那一半。一个 intent 至多一行。

| 列 | 说明 |
|---|---|
| `intent_id` | 唯一 |
| `site_id` | |
| `state` | `starting` / `working` / `finished` / `stopped` / `failed` |
| `lead_agent_id?` | 当前的 teamlead |
| `tried` INTEGER | 已按 `intent.start_try` 的哪个值启动过 |
| `fail_reason?` | `failed` 时：目录不在、harness 起不来等，原样记下 |
| `handoff_message_id?` | intent 结束的 handoff 那条消息。`finished` 时必填 |

**`line`** 分支线。

| 列 | 说明 |
|---|---|
| `intent_id` `no` `title` | |
| `branch?` `base?` `worktree?` | 不产出代码的线三者为空 |
| `state` | `open` / `closed` / `dropped` |
| `handoff_message_id?` | 分支线结束的 handoff 那条消息。`closed` 和提合并请求时必填 |

合并没合并不存在这里：从 `merge_request` 和 `merge` 读。

**`task`**

| 列 | 说明 |
|---|---|
| `intent_id` `no` | |
| `line_id?` | 不属于任何线的任务（调研、整件 intent 的 gate）为空 |
| `kind` | `implement` / `review` / `gate` / `research` |
| `title` `text` | |
| `state` | `todo` / `doing` / `delivered` / `dropped`；gate：`todo` / `waiting` / `answered` / `dropped` |
| `agent_id?` | 做它的 agent，只能是 `agent` 表里的一行；gate 为空 |
| `blind` INTEGER | 盲审 |
| `reviews?` | 审查任务审的是哪个任务 |
| `reviewed_sha?` | 审查任务交付时填：审的是哪个提交 |
| `cause?` | 由哪条 finding 引出（修复任务靠它识别） |
| `harness?` `model?` | 交付时从做它的 agent 抄下，供显示「实现和审查各用了什么模型」 |
| `delivery_message_id?` | 交付说明那条消息。交付时必填 |
| `result?` `answer_id?` | gate 的结果（`pass` / `fail`）和使它完成的那条回答 |

**`task_dep`**（`task_id`，`after_id`）

**`evidence`**（`task_id`，`command`，`result`，`attachment_id?`）

**`finding`**（`task_id`，`no`，`level`：`P1`/`P2`/`P3`，`text`，
`state`：`open` / `accepted` / `rejected` / `deferred`，`decided_by?`，`decided_note?`，`fix_task_id?`）
由 teamlead 决定。人不直接决定：人在频道里说，或在 gate 上答。

**`commit_link`**（`task_id`，`sha`，`subject`）由 `Task:` 尾注扫描得到。

**`merge_request`**

| 列 | 说明 |
|---|---|
| `line_id` `intent_id` | |
| `branch` `head_sha` | 已经推到远端的分支和提交号 |
| `state` | `requested` / `withdrawn` |

**`note`**（`intent_id`，`task_id?`，`agent_id`，`text`）进度记录。新会话接手时读它。

**`agent`**

| 列 | 说明 |
|---|---|
| `project_id` `intent_id?` | manager 的 `intent_id` 为空 |
| `role` | `manager` / `teamlead` / `worker` |
| `name` `harness` `model?` `dir` | |
| `session?` | harness 自己的会话编号，恢复时用 |
| `generation` INTEGER | 每次启动或恢复加 1 |
| `turn` INTEGER | 当前或最近一个回合的序号，代次内递增 |
| `state` | `starting` / `idle` / `working` / `blocked` / `lost` / `stopped` / `closed` |
| `state_since` `started_by` | |
| `close_outcome?` | 关闭结果，JSON（含没能结束和无法核实的进程） |

**`approval`** 一条审批请求。见 [inputs.md](inputs.md) 第 3 节。

**`machine_harness`**

| 列 | 说明 |
|---|---|
| `machine_id` `harness` | 唯一 |
| `version` | 机器自己探测 |
| `checked_version?` | 跑过行为测试的版本（[runtime.md](runtime.md) 第 4.4 节） |
| `quota` `quota_until?` `quota_seen_at?` | `ok` / `exhausted`。只记最近一次遇到的限制 |

机器流里还有：agent 的消息、intent 频道的排序、投递记录（[chat.md](chat.md)）；
`gate_result`、`approval_result`、`agent_order_result`（[inputs.md](inputs.md)）；
`attachment`（`sha256`，`name`，`mime`，`size`；人上传的在项目流）。

### 3.3 第 1 版有、这一版没有的表和列

`site_probe`、`chore`、`decision`、`receipt`、`orphan`、`change`、`sync_cursor`；
`rev` 列；`site.push`、`project.merge_confirm`、`project.staffing`、`project.key`、
`line.review_cap`；各表的 `handoff` 正文列。原因见 [changes.md](changes.md)。

### 3.4 不同步的本机表

| 表 | 内容 |
|---|---|
| `meta` | `machine_id`、`schema_version` |
| `packet` | 变更集（第 4 节） |
| `token` | 令牌（[runtime.md](runtime.md) 第 6 节） |
| `route` | （`machine_id`，`ssh`）：本机连那台机器用的 ssh 目标 |
| `sync_state` | 每条流、每台对端最近一次的错误，供页面显示 |

## 4. 变更集

同步用 SQLite 的 session 扩展。没有自造的变更格式。

### 4.1 怎样产生

- 存储层只有**一个写连接**，上面挂着 session，登记了全部同步表。其余连接都以只读方式打开
  （对它们执行写语句会被 SQLite 拒绝；有一条测试专门验证）。
- 一次写入 = 一个事务：执行写入 → 从 session 取出这次事务的变更集 → 按 4.3 核对 →
  把变更集作为一行插入 `packet` → 提交。变更集和它描述的改动同时提交或同时不提交。
- `packet` 表自己不在 session 里。

```
packet(stream,            -- 'P' 或机器的 id
       seq INTEGER,       -- 流内从 1 起连续；(stream, seq) 是主键
       id,                -- 这个包自己的 UUID
       prev,              -- 同一条流上一包的 id；第一包为空
       at, actor,         -- 时间；谁写的（'human'、agent 的 id、'workriver'）
       schema INTEGER,    -- 写入时的 schema_version
       changeset BLOB)
```

### 4.2 全部保留

- 变更集一个都不删，首版不压缩、不做快照。新机器加入、落后很多的机器、项目级数据的重建
  （第 6.3 节）都走同一条路：从头或从自己的进度按序重放。
- 每台机器存全部的流（自己的、项目流、页面机器转来的别的机器的流）。
- **增长**：一行数据大致存两份（表里一份，包里一份）；更新再多存一份改动前后的值。
  库的大小约为「历史上写过的全部数据」的两倍，只增不减，每台机器都是这么大。
  大头是对话正文和交付说明；agent 的输出不在库里（[runtime.md](runtime.md) 第 3 节）。
  同步探针在约 200 MB 的库上测得延迟不随库的大小变化。机器页显示库和 `packet` 表的大小。
  什么时候需要压缩，等看到真实的增长再定。
- **变更集缺失**：被要求的 `(stream, seq)` 不在 `packet` 表里（表损坏、被人手工删过）时，
  发送方明确回答「缺失：流 X 第 n 包」。这条流对这台对端的同步停下，页面显示这句话。
  没有绕过的办法，也不自动修复。
- 页面上「这一行怎么变成这样」的历史就是按行过滤后的变更集，不另存。

### 4.3 核对归属（写入时和接收时用同一个函数）

遍历变更集里的每一条改动：

1. 表必须是同步表。
2. `INSERT`：新行的 `owner` 必须等于这个包的流（项目流是 `hub`）。
3. `UPDATE`：库里现有那一行的 `owner` 必须等于这个包的流；不许改 `owner` 和 `id`。
4. `DELETE`：一律不许。

任何一条不符合，本机写入就回滚并报错（程序错误）；接收就拒绝整个包，同步停下并显示。

### 4.4 schema 的变化

- 两台机器同步前先对 `schema_version` 和 workriver 版本，不一致就不同步（第 5.3 节）。
  session 扩展遇到对不上的表会不声不响地跳过，所以不能靠它自己发现。
- 因为要能从第 1 包重放，旧的变更集必须能应用到新的表上。首版的规则：**schema 只做两种
  改动：加新表；在表的末尾加可空或带默认值的列。** 改名、删列、改类型不做。
- 这条规则依赖 session 扩展「表比变更集多出末尾的列时仍可应用」的行为。本文没有验证它，
  N1 的第一件事是验证；不成立时见主文档第 10 节第 6 条。
- 每次改 schema 都跑一条测试：把一份保留下来的历史变更集从头重放到新 schema 上，
  结果与旧 schema 上的逐行相同。

## 5. 同步

### 5.1 拓扑：页面机器是 hub

- 只有页面机器发起连接、发起拉取和推送。别的机器被动应答，互不相连。
- 页面机器把每台机器的流转发给其它机器。每台机器最终有全量。
- 页面机器只转发，不改别人的流。
- 接收规则：**只接受当前页面机器发来的包；包可以属于别的机器的流。**

```mermaid
flowchart LR
  subgraph H[页面机器 H]
    hp[(P, M_H, M_B, M_C)]
  end
  subgraph B[机器 B]
    bp[(P, M_H, M_B, M_C)]
  end
  subgraph C[机器 C]
    cp[(P, M_H, M_B, M_C)]
  end
  B -- "有变化：M_B 到第 n 包" --> H
  H -- "拉 M_B" --> B
  H -- "推 P、M_H、M_C" --> B
  C -- "有变化" --> H
  H -- "拉 M_C" --> C
  H -- "推 P、M_H、M_B" --> C
```

### 5.2 连接

页面机器对每台机器保持**一条一直开着的连接**（一个 `ssh` 子进程，
[code.md](code.md) 第 3 节）。上面走两样：

- 对方发来的「有变化」通知；
- 页面机器发起的拉取和推送。

必须常开：实测同一条连接上单跳 p95 是 13.7 ms，对话往返 p95 是 24.0 ms；每次同步新开一个
ssh 通道是约 214 ms。附件、agent 的输出、代码差分不走这条连接（[code.md](code.md) 第 3.3 节），
免得大块数据挡住对话。

### 5.3 协议

连接里是 JSON-RPC 消息；变更集按 base64 放在消息里。

| 消息 | 方向 | 内容 |
|---|---|---|
| `hello` | 双方各一次 | `{machine, app, schema, hub, progress}`。`hub` 是自己记录的页面机器；`progress` 是每条流的 `(seq, id)` |
| `changed {stream, seq}` | 对方 → 页面机器（通知） | 对方自己的流有了新包 |
| `pull {stream, after, limit}` → `{packets}` 或 `{missing: seq}` | 页面机器 → 对方 | 取对方自己的流 |
| `push {stream, packets}` → `{progress}` 或错误 | 页面机器 → 对方 | 送项目流和别的机器的流 |

**先对版本**：`hello` 里 `app` 或 `schema` 不相等，双方都不同步，连接标为「版本不一致」，
页面在该机器和它的 intent 上显示两边的版本。升级后重连即恢复。

**先对身份**：对方记录的页面机器不是连上来的这台时，按第 6 节处理；否则拒绝，显示
「〈对方〉认的页面机器是〈另一台〉」。

**接收一个包**（一个事务）：

1. 进度：`seq` 必须等于本机这条流的进度加 1，`prev` 必须等于本机这条流最后一包的 `id`。
   `seq` 不大于进度且 `id` 相同：重复，跳过。`seq` 跳号：拒绝，等缺的那包。
   `seq` 相同而 `id` 不同、或 `prev` 对不上：**发散**，停下并显示（项目流的发散按 6.3 重建）。
2. 包的 `schema` 大于本机的：拒绝（不该发生，版本已对过）。
3. 按 4.3 核对归属。
4. 应用变更集。**任何冲突一律中止**（行已存在、行不存在、旧值对不上、约束失败都算）：
   事务回滚，这条流对这台机器的同步停下，页面显示冲突的表和行。不自动覆盖。
   每行只有一个写者、包按序应用，所以冲突只可能来自程序错误或有人手工改了库。
5. 把包原样插入本机的 `packet`（页面机器靠它转发，别的机器靠它日后重放和显示历史）。
6. 提交。提交后本机按收到的改动触发反应（[code.md](code.md) 第 2 节）。

**页面机器的循环**（由事件驱动，没有定时拉取）：

- 收到 `changed`，或刚连上时 `hello` 显示对方自己的流比本机的进度新 → `pull` 直到追平。
- 本机的 `packet` 有了对方没有的包（自己刚写的，或刚从别的机器拉来的）→ `push`。
  对方的进度来自 `hello` 和每次 `push` 的回答，只放在内存里，重连时重新问。

拉和推互不影响：往 B 推的时候出了冲突，从 B 拉照常进行。

**断线**：没有待发队列。没发出去的就是对方进度之后的包，本来就在 `packet` 表里。

### 5.4 重连后的处理顺序

一台机器掉线期间，人可能给它写了好几条输入，同时项目级的状态也变了（比如 intent 被放弃）。
连上后这台机器：

1. **先收齐**：把页面机器在 `hello` 里报的项目流进度之前的包全部应用完。这期间到达的
   人的输入只落库，不处理。
2. **落实项目级状态**：按收齐后的状态执行项目级的反应（intent 已放弃 → 停 team）。
3. **再逐条处理输入**：还没有结果的输入，按人写下的顺序（`id` 的顺序）一条一条处理。
   每条都在本机自己的事务里核对目标后执行并写结果，或者写「失效」和原因
   （[inputs.md](inputs.md) 第 1 节）。

平时在线也是这个顺序，只是每次只有一两个包。

### 5.5 不随行同步的东西

| 东西 | 在哪 | 怎么看 |
|---|---|---|
| 代码差分 | 地点所在机器的仓库 | 页面机器用 scan 的 ssh 执行器到那台机器现算 |
| 附件文件 | 写入它的机器的 `<data>/files/<sha256>` | 现取 |
| agent 的输出、整条审批请求 | agent 所在机器的 sidecar 目录 | 现取；打开着的时候跟着更新 |
| 机器负载 | 各机器自己的采样文件 | 现取 |

对方掉线时看不了，页面在原位置显示「〈机器〉掉线，暂时看不到」。

### 5.6 构建依赖

`rusqlite` 开 `bundled` 和 `session` 两个特性。`session` 会带上 `buildtime_bindgen`，
构建机器上要有 libclang。用户已接受。CI 和开发机的准备写进 `docs/getting-started.md`。

## 6. 页面机器的交接

`hub` 表最新一行说明谁是页面机器。只有它开页面服务、跑 manager、写项目流、发起同步。
首版没有裁决机制：不比代次，不保留败方的改动，不处理「两边都接管了」。靠的是下面两条路
都保证旧机器先停或者作废。

### 6.1 正常交接（旧页面机器 A 在线）

人在 A 的页面上（或 A 上的命令行）执行「把页面交给 B」。只有人能做。

1. **预查**：A 让 B 报告它的 `route` 表里有没有每台机器的 ssh 目标、连不连得上。
   缺的列出来，人补上（`workriver machine route`，在 B 上）或确认不管。
2. **核对待办**：A 让每个项目的 manager 确认未完成的事都已记成 `todo`
   （[runtime.md](runtime.md) 第 7 节）。manager 答复后，或人确认不等后，继续。
3. **停写**：A 关闭 manager，页面变成只读。
4. **交出**：A 在项目流里写最后一包：`hub`（`machine_id = B`，`how = handover`）。
   这一包落盘后 A 就不再是页面机器，重启也一样（它读自己的 `hub` 表）。
5. A 把项目流和它有的所有流推给 B，直到 B 确认收到最后那一包。没推到就一直重试；
   这一步没有取消。
6. B 应用到那一包时成为页面机器：启动页面服务和 manager，从第 n+1 包接着写项目流，
   连接其它机器。A 的页面显示「已交给 B」。
7. B 连到 C 时，C 记录的页面机器还是 A。规则：**连上来的机器不是本机记录的页面机器时，
   只收它转来的、接着本机进度的项目流；其中出现把页面交给它的那一包之后，才把它当页面机器。**

没有登记目录在 B 上的项目：照常显示和对话，标为「本机没有检出，不能合并」。

### 6.2 应急启用（A 确实回不来）

人在 B 上执行 `workriver hub enable --emergency`。命令先显示「B 的项目流到第 m 包，
最后一包写于〈时间〉；A 上没同步出来的项目级改动（含人的输入和 manager 的话）会作废」，
要人输入确认。

1. B 连它够得着的每台机器，读它们的项目流进度。谁比 B 新，B 就从它那里取来缺的包
   （这些包是 A 写的，只是经别的机器转了一手）。
2. B 在项目流里接着写一包：`hub`（`machine_id = B`，`how = emergency`）。
3. B 启动页面服务和 manager。
4. 别的机器遇到 `how = emergency` 的那一包时接受 B 为页面机器。这是凭人在 B 上的确认；
   workriver 不验证 A 真的回不来。

### 6.3 旧机器以后回来

A 回来时还以为自己是页面机器：它开着页面，跑着 manager，试着连别的机器（别的机器已经不认它，
拒绝）。B 连上 A 后：

1. `hello` 显示双方的项目流在第 m 包之后不同（`id` 不同）。A 记录的页面机器不是 B，
   但 B 的项目流里有 `emergency` 那一包。
2. A 停止页面服务和 manager，不再写项目流。
3. **A 重建项目级数据**：删掉本机所有 `owner = hub` 的行和项目流的包，从 B 把项目流
   从第 1 包重放一遍。A 自己在第 m 包之后写的项目级改动就此作废，不保留。
4. A 的机器流不受影响，B 从自己的进度接着拉。A 以后是一台普通机器。
5. 重建之后，本机有 team 而它的 intent 已经不在项目级数据里（那条 intent 正是被作废的改动）：
   按「intent 已放弃」处理，停掉这个 team。它做过的事还在机器流里，manager 看得到，
   要继续就新建 intent 接替。

同一条规则也用于应急启用时没连上、项目流又比 B 新的其它机器：它们回来时项目流对不上，
同样重建。

**这条路的代价**写在命令的确认提示里：作废的改动不会出现在任何列表里。如果 A 其实还活着、
有人还在用它的页面，那段时间两边都在写、都可能做了 git 合并，workriver 不处理。
所以应急启用只在确认 A 回不来时用。

# next：新模型的整体设计

状态：待用户确认的设计。只有设计，没有实现。它取代 i31 架构第 6 版
（`feat/i31-arch-r4` 上的 `docs/design/runtime-r4.md`）；那一版里仍然有效的部分
（sidecar、令牌、审批整条保留、统一鉴权）已并入本文。

分文件：

| 文件 | 内容 |
|---|---|
| 本文 | 概览、概念、架构图、状态机、权限、端到端流程、页面、与用户决定有出入之处、未决问题、实施计划 |
| [data.md](data.md) | 全部表、归属、编号、变更记录、同步协议、人的输入怎样到达、页面机器的接管 |
| [runtime.md](runtime.md) | 进程与连接、sidecar 协议、Claude / Codex 适配层、身份（令牌）、命令、审批、会话恢复、模型分工 |
| [code.md](code.md) | crate 划分与依赖方向、反应、机器间传输、现有代码里可作素材的与弃用的、审查检查项 |

## 1. 一页概览

- **没有 workspace，没有 unit，没有 Herdr。** 侧边栏是「项目 → intent」。
- **一个项目一个 manager**，跑在页面机器上，只管项目级的事。**一个 intent 交给一个 team**，
  team 整体在一台机器的一个地点上，由 teamlead 自己组织。人可以直接和 teamlead 对话。
- **每台机器一个库**（SQLite，正式的关系表）。**每行只有归属机器能写。** 同步是两台机器
  各把自己的行发给对方。
- **跨机器的一切都是行。** 委派是一行 `intent`；人的回复是一行 `message`；gate 确认、审批答复
  是一行 `decision`；对方照做后回一行 `receipt`。没有回执就显示「未送达」。没有消息队列。
- **掉线不停工。** agent 的命令只到本机的守护进程。team 在本机继续，连上后补同步。
- **agent 都由 workriver 启动和持有**：每个 agent 一个 sidecar，sidecar 经 WebSocket 连本机
  守护进程。Codex 走 app-server；Claude 有两个候选（Rust 直连，或整个 sidecar 用 Node 加官方
  SDK），未定，推荐前者。manager、teamlead、worker 用同一套 `workriver agent …` 命令，
  不知道底下是什么。
- **身份只有一套**：人、agent、sidecar、别的机器都凭令牌，从同一个入口进，在那里变成主体，
  再过一张权限表。
- **会话断了靠库接手**：`workriver brief` 按角色从表里生成接手说明。所以交付必须带 handoff。
- **页面服务同一时刻只在一台机器上**，换机器要人显式接管。
- **代码按层分成 9 个 crate**，依赖方向由编译器保证。
- **重做就做彻底**：旧机制（事件表、Herdr、进程链身份、隧道、workspace、unit）整个去掉，
  不并存，不为留住旧代码迁就旧结构。

## 2. 概念

同一个概念全文只用下面这个词。

| 词 | 含义 | 表 |
|---|---|---|
| 机器 | 一台跑 workriver 的电脑 | `machine` |
| 页面机器 | 当前开着页面服务的那台机器。同一时刻只有一台 | `hub` |
| 项目 | 一个代码仓库及其目标。一个项目一个 manager | `project` |
| 地点 | 「机器:目录」：项目在某台机器上的检出。带权限（能否推送、审批方式）；能力（装了哪些 harness、额度）来自它所在的机器 | `site`、`machine_harness` |
| manager | 项目的 agent，面向人。把人的话变成 intent、选地点委派、排优先级、按顺序合并、向人汇总。不做 intent 内部的传话人 | `agent` |
| intent | 一件自主完成的工作。事前不要求拆分 | `intent`（项目一侧）+ `team`（执行一侧） |
| team | 执行一个 intent 的全部 agent，在一个地点上。一个 intent 一个 team | `team` |
| teamlead | team 的负责 agent。自己做，或开 worker 和 worktree。gate 和细节直接面向人。向 manager 汇总 | `agent` |
| worker | teamlead 用 `workriver agent start` 开的 agent，做一个或几个任务。harness 自带的子 agent 和自己起的进程不算 worker | `agent` |
| 分支线 | intent 内的一条分支，加上围绕它的任务链（实现 → 审查 → gate）、审查轮数上限、合并请求。不面向人；页面上显示为 workflow 里的一条泳道，名字是分支名 | `line` |
| 任务 | 交给一个 agent 的一件事（实现、审查、调研），或只有人能做的 gate | `task` |
| finding | 审查（或人在 gate 上）发现的问题：接受、拒绝、推迟。接受的引出任务 | `finding` |
| gate | 只有人能做的任务 | `task`（`kind = gate`） |
| 合并请求 | teamlead 对一条审查通过的分支线提出；manager 按项目顺序处理 | `merge_request`、`merge` |
| handoff | 任务、分支线、intent 结束时必须写的交付物。intent 的 handoff 就是给 manager 的汇总 | 各表的 `handoff` 列 |
| 委派 | manager 把一个 intent 交给一个地点 | `intent.site_id`、`brief` |
| 接替 | 新开一个 intent 标明「接替 X」，X 标为已放弃 | `intent.supersedes` |
| 分出 | 新开一个 intent 标明「从 X 分出」，接走 X 未开始的部分 | `intent.split_from` |
| 待办 | 项目下悬而未决的事。manager 的交接靠它 | `todo` |
| 审批 | harness 请求人放行一个操作 | `approval` |
| 决定 | 人（或 manager）对别的机器上的行做的决定 | `decision` |
| 回执 | 目标机器对一条消息或决定的确认 | `receipt` |
| sidecar | 持有一个 agent 进程的小进程 | — |
| 守护进程 | 每台机器一个，持有本机的库（暂定名，不是一个代码模块） | — |

关于「分支线」的命名：它替代 unit 里「分支 + 任务链」的那一半；unit 里「面向人的工作分组」
的那一半归了 intent。表名 `line`。不产出代码的线（纯调研）没有分支。

## 3. 架构

```mermaid
flowchart TB
  human((人)) --> page[浏览器页面]

  subgraph hubm[页面机器 A]
    direction TB
    page -- "HTTP + 变更流" --> nodeA
    subgraph nodeA[守护进程]
      direction TB
      serveA[serve：页面服务 / 本机 API] --> rulesA[rules：业务规则 + 权限]
      rulesA --> storeA[(store：A 的库)]
      storeA -. "变更通知" .-> reactA[反应]
      syncA[sync]
    end
    reactA -- "启动 / 发话 / 回答" --> scM[sidecar] --> mgr[manager]
    reactA --> scA[sidecar] --> tlA[teamlead / worker]
    mgr -. "workriver 命令（令牌）" .-> serveA
    tlA -. "workriver 命令" .-> serveA
    scM == "WebSocket：事件上行" ==> serveA
    scA == "WebSocket：事件上行" ==> serveA
  end

  subgraph teamm[机器 B]
    direction TB
    subgraph nodeB[守护进程]
      direction TB
      apiB[serve：本机 API] --> rulesB[rules] --> storeB[(store：B 的库)]
      storeB -. "变更通知" .-> reactB[反应]
      syncB[sync]
    end
    reactB --> scB1[sidecar] --> tlB[teamlead]
    reactB --> scB2[sidecar] --> wB[worker]
    tlB -. "workriver 命令" .-> apiB
    wB -. "workriver 命令" .-> apiB
    scB1 == "WebSocket" ==> apiB
    scB2 == "WebSocket" ==> apiB
    repoB[(项目的检出)]
  end

  syncA <-- "link：ssh 子进程里的一条管道<br/>各发各的行；现取附件、agent 日志" --> syncB
  nodeA -- "ssh：现算代码差分（scan）" --> repoB
```

| 线 | 含义 |
|---|---|
| 细实线 | 请求或命令；`sidecar → agent` 是子进程管道 |
| 粗线 | sidecar 主动连守护进程的 WebSocket：事件上行，指令下行（不轮询） |
| 虚线 | agent 的 `workriver` 命令，只到本机；库的变更通知 |
| 双向线 | 机器之间唯一的连接。总是页面机器连出去 |

数据怎样流：

1. 写入只发生在归属机器：命令行或页面 → serve → rules（先授权，再检查）→ store（一个事务）。
2. store 提交后发变更通知。反应据此启动 agent、给 agent 发话、照决定改行；sync 据此告诉
   对方「有新的」；serve 据此告诉页面。
3. 对方拉走自己没有的变更，写进自己的库，触发它那边的反应。
4. 差分、附件、agent 日志不随行走，看的时候向所在机器现取。

## 4. 状态机

### 4.1 intent（项目一侧，页面机器写）

```mermaid
stateDiagram-v2
  [*] --> draft: manager 记下
  draft --> delegated: 委派到一个地点
  draft --> abandoned: 不做了
  delegated --> done: team 的 handoff 已收到，合并请求都已处理
  delegated --> abandoned: 人放弃 / 被接替
  done --> [*]
  abandoned --> [*]
```

`supersedes` 和 `split_from` 在新 intent 创建时写定，不是状态。

### 4.2 team（执行一侧，team 所在机器写）

```mermaid
stateDiagram-v2
  [*] --> starting: 收到委派
  starting --> working: teamlead 就绪
  working --> finished: 写了 intent 的 handoff
  starting --> stopped: 收到已放弃
  working --> stopped: 收到已放弃
  finished --> [*]
  stopped --> [*]
```

页面上 intent 显示的状态由两行加连接合成：

| 显示 | 条件 |
|---|---|
| 草稿 | `intent.draft` |
| 等待开始 | `delegated`，还没有 `team` 行（未同步到，或对方未启动） |
| 进行中 | `team.working` |
| **等你** | 该 intent 下有：`waiting` 的 gate、`pending` 的审批、teamlead 发给人而未读的消息、待人确认的合并 |
| 卡住 | teamlead 的 agent 是 `stopped` 或 `blocked` 且没有待人处理的事 |
| 掉线 | team 所在机器的连接断着。同时显示最后同步的时间 |
| 版本不一致 | 连接对版本失败 |
| 已完成 / 已放弃 | `done` / `abandoned` |

### 4.3 分支线

```mermaid
stateDiagram-v2
  [*] --> open
  open --> merge_requested: 审查通过 + 写了 handoff
  merge_requested --> merged: manager 合并
  merge_requested --> open: 冲突退回
  open --> dropped
  merged --> [*]
  dropped --> [*]
```

提合并请求的条件（规则检查，不满足即拒绝）：

- 线上的任务都已交付或放弃；
- 最后一轮审查之后没有 `open` 或已接受而未修的 finding；
- 写了 `handoff`；
- intent 没有被放弃。

审查轮数：一条线上已交付的审查任务数达到 `review_cap` 后，再开审查任务前必须有一个人回答过的
gate（人决定继续审、就此合并还是放弃）。

### 4.4 任务

```mermaid
stateDiagram-v2
  [*] --> todo
  todo --> doing: start
  doing --> delivered: deliver（必须带 handoff）
  todo --> dropped
  doing --> dropped
  delivered --> [*]
  dropped --> [*]
```

gate：`todo` → `waiting`（前置任务都已交付）→ `answered`（人的 `decision`：通过 / 不通过，
不通过时带 finding）。

- 交付时没有 `handoff` 就拒绝。审查任务的交付带 finding（可以为零条）。
- 盲审：`blind` 的审查任务在交付前，做它的 agent 只看得到自己的任务。

### 4.5 finding

`open` → `accepted`（引出 `fix_task_id`）/ `rejected` / `deferred`。
由 teamlead 决定，或由人决定（在 gate 上，或直接在页面上）。人的决定可以覆盖 teamlead 的。

### 4.6 合并请求

```mermaid
stateDiagram-v2
  [*] --> requested: teamlead 提出（team 机器写 merge_request）
  requested --> queued: 同步到页面机器，manager 排进顺序（页面机器写 merge）
  queued --> merged: manager 合并（需要时先等人确认）
  queued --> returned: 冲突或不合格，退回
  merged --> [*]
  returned --> [*]: 线回到 open，修好后提新的请求
  requested --> withdrawn: teamlead 撤回
```

### 4.7 agent

`starting` → `idle` ⇄ `working` ⇄ `blocked`（有待答的审批）；任何时候 → `stopped`
（进程没了，可恢复）→ `starting`（恢复，代次加 1）；→ `closed`。

## 5. 权限

入口把令牌变成主体（[runtime.md](runtime.md) 第 4 节），然后只有一个函数：`authorize(主体, 动作, 目标)`，一张写在代码里的表（`workriver-rules/src/access/`）。
每条路由、每个命令、每个反应都先过它。**包含关系不传递权限**：包含只用来判断目标在不在
调用者的范围里；每种对象上能做什么，各自明写。

主体的角色和范围：

| 角色 | 范围 |
|---|---|
| 人 | 全部 |
| manager | 它的项目 |
| teamlead | 它的 intent |
| worker | 它的任务（`task.agent_id` 是它）所在的 intent 里，表中写明的那些对象 |
| 盲审 worker | 只有它的任务，直到交付 |
| sidecar | 只有它那个 agent 那一代的 `/api/sidecar` |
| 机器 | 另一台机器经连接：只有同步和现取（`/api/peer`） |

| 对象 · 动作 | 人 | manager（本项目） | teamlead（本 intent） | worker | 盲审 worker |
|---|---|---|---|---|---|
| 项目 · 读 | ✓ | ✓ | ✓ | ✓ | ✓ |
| 项目 · 建、改设置、归档 | ✓ | — | — | — | — |
| 机器、地点 · 读 | ✓ | ✓ | ✓ | ✓ | — |
| 机器 · 登记、移除；接管 | ✓ | — | — | — | — |
| 地点 · 登记 | ✓ | ✓ | — | — | — |
| 地点 · 改权限 | ✓ | — | — | — | — |
| intent · 读 | ✓ | ✓ | 本 intent，及它接替 / 分出自的那个 | 本 intent | — |
| intent · 建、改、排序、委派、接替、分出、放弃、标完成 | ✓ | ✓（分出、接替、放弃要先有人的确认） | — | — | — |
| team · 写 handoff、结束 | — | — | ✓ | — | — |
| 分支线 · 读 | ✓ | ✓ | ✓ | ✓ | — |
| 分支线 · 建、改、放弃、提合并请求 | — | — | ✓ | — | — |
| 任务 · 读（含交付说明、证据） | ✓ | ✓ | ✓ | ✓ | 只有自己的 |
| 任务 · 建、改、放弃 | — | — | ✓ | — | — |
| 任务 · 开始、交付、记证据、记进度 | — | — | ✓ | 自己的任务 | 自己的任务 |
| gate · 回答 | ✓ | — | — | — | — |
| finding · 读 | ✓ | ✓ | ✓ | ✓ | 只有自己写的 |
| finding · 决定 | ✓ | — | ✓ | — | — |
| 合并 · 排序、合并、退回 | ✓ | ✓ | — | — | — |
| 合并 · 确认（`merge_confirm = human` 时） | ✓ | — | — | — | — |
| 待办 · 读写 | ✓ | ✓ | — | — | — |
| chore · 建 | — | ✓ | ✓ | ✓ | ✓ |
| chore · 标完成 | ✓ | — | — | — | — |
| 消息 · 与 manager 的对话：读、写 | ✓ | ✓ | — | — | — |
| 消息 · 与 team 的对话：读 | ✓ | ✓ | ✓ | — | — |
| 消息 · 与 team 的对话：写 | ✓ | ✓（给 teamlead） | ✓ | — | — |
| agent · 启动 worker、发话、读输出、取消、关闭 | ✓（任何 agent） | — | 本 intent 的 worker | — | — |
| agent · 读状态 | ✓ | ✓ | 本 intent | 本 intent | — |
| 审批 · 回答 | ✓ | — | — | — | — |
| 残留进程 · 列出 | ✓ | — | 本 intent 的 | — | — |
| 残留进程 · 关闭 | ✓ | — | — | — | — |
| 附件 · 加、读 | ✓ | ✓ | ✓ | ✓ | 只有自己任务上的 |

人不直接写 team 的行，所以表里「任务 · 建」等对人是「—」：人通过对话和决定让 teamlead 去做。
不防的事：同一账户下绕过 workriver 直接改库文件、互读环境变量或令牌。

## 6. 端到端流程

### 6.1 提需求 → 委派 → 执行 → gate → 合并

```mermaid
sequenceDiagram
  actor U as 人
  participant M as manager（页面机器 A）
  participant A as A 的库
  participant B as B 的库
  participant T as teamlead（机器 B）
  participant W as worker（机器 B）
  U->>M: 页面上说需求
  M->>A: intent（draft）
  M->>A: 委派：site = B:/repo，brief（含规则）
  A-->>B: 同步
  B->>T: 反应：建 team，启动 teamlead，首条提示 = 指引 + brief
  T->>B: 建分支线、任务；agent start worker
  B->>W: 启动
  W->>B: task deliver（handoff）
  T->>B: 审查任务（另一家模型）→ finding → 决定 → 修 → 再审
  T->>B: gate（请人试用）
  B-->>A: 同步；页面在该 intent 上标「等你」
  U->>A: 页面上回答 gate（decision）
  A-->>B: 同步
  B->>T: 反应：gate 改为 answered，告诉 teamlead，写 receipt
  T->>B: 线的 handoff + merge_request
  B-->>A: 同步
  M->>A: merge（queued）；需要时等人确认
  M->>M: git fetch 该分支，按顺序合并
  M->>A: merge（merged）
  A-->>B: 同步；线改为 merged
  T->>B: team 的 handoff，finished
  B-->>A: 同步
  M->>A: intent done；向人汇总
```

合并在页面机器上该项目的地点里做。manager 取分支的来源写在 `merge_request.source`：
已推送就从远端取；没推送就从 team 的地点经 ssh 取（`git fetch <ssh 目标>:<目录> <分支>`）。
取和合并是 manager 自己用 git 做的，workriver 只记录。冲突时 manager 写 `merge`
（`returned`，说明冲突在哪），线回到 `open`，teamlead 修好后提新的请求。

### 6.2 掉线与恢复

1. 连接断了（`ssh` 子进程退出）。页面机器把机器 B 标为掉线，B 上的 intent 显示「掉线，
   最后同步于〈时间〉」。
2. B 上一切照旧：agent 的命令只到 B 的守护进程，行写进 B 的库。
3. 这期间人在页面上给 B 的 team 的输入写进 A 的库，显示「未送达：B 掉线」。
   B 上等人的 gate 和审批一直等着。
4. 页面机器按退避重连。连上后先对版本，然后两边各从游标接着拉。
5. B 收到人的输入，照做，写回执。A 收到 B 这段时间的行，页面更新，「未送达」消失。

### 6.3 接替

等不起时：

1. manager 提出，人确认。
2. manager 新开 intent Y（`supersedes = X`），`brief` 里写明从哪里接着做：远端有 X 已推送的
   分支就写上分支名；没有就是整件重做。把 X 标为 `abandoned`。委派 Y 到另一个地点。
3. Y 的 teamlead 启动时，`brief` 给它 X 最后同步到的状态（任务、handoff、进度记录）。
4. 旧机器回来：收到 X 已放弃 → 反应 `StopTeam`：关闭 X 的 agent，`team.state = stopped`。
   它掉线期间提的合并请求被页面机器退回（intent 已放弃）。它的行照常同步过来，留作记录。

workriver 不替 team 推代码，也不要求推。

### 6.4 分出

1. intent X 变大。manager 提出，人决定。
2. manager 新开 intent Z（`split_from = X`），`brief` 写明接走哪些未开始的部分；委派到一个地点
   （可以是同一个）。
3. manager 告诉 X 的 teamlead。X 的 teamlead 把那些未开始的任务标为 `dropped`，说明写
   「分给 Z」。Z 的 teamlead 自己建任务。行不在 intent 之间移动。

### 6.5 卡住

| 谁卡住 | 谁处理 | 怎么知道 |
|---|---|---|
| worker 等审批 | 人，在页面上答 | `approval` 行；intent 标「等你」 |
| worker 停了、空转、做错方向 | teamlead：发话、取消、关闭重开 | `agent.state` 和 `state_since`（`workriver agent status`）；任务交付时的通知 |
| teamlead 停了 | 守护进程先自动恢复（[runtime.md](runtime.md) 第 6 节）；恢复不了，manager 从同步来的 `agent` 行看到，报告人 | `agent.state = stopped`；页面显示「卡住」 |
| teamlead 等额度 | 同上；页面显示恢复时间 | `machine_harness.quota` |
| 机器掉线 | manager 报告人；人决定等还是接替 | 连接状态 |

agent 不替别的 agent 回答审批。

## 7. 页面

- **侧边栏**：项目 → intent。intent 行上：编号和标题、所在机器的短名、状态（4.2 的表）。
  「等你」用醒目的标记，并排在项目内最前。项目行上汇总有几件在等人。没有登记目录在页面机器
  上的项目标「本机没有检出，不能合并」。
- **中间**：选中项目时是与 manager 的对话和 intent 列表（顺序即优先级）。选中 intent 时：
  上面是 workflow（每条分支线一条泳道，任务是节点，gate 和合并请求在线上），下面是与
  teamlead 的对话。
- **对话里**：消息；审批卡（选项按 harness 给的原样，渲染不了的差分显示原文）；gate 的表单；
  未送达的标记；可以展开看 teamlead 或某个 worker 的输出，并给它发话或停止它的当前回合。
- **点进去才显示**：任务详情（交付说明、handoff、证据、finding）、代码差分、附件、
  一行的变更历史。
- **机器页**：机器、连接状态、每个地点的能力和权限、残留进程（可关闭）、接管后的
  「未同步的改动」列表。
- 数据：每个视图读自己的接口；变更流告诉页面哪些表的哪些行变了，页面只重读相关的视图。

## 8. 任务书「还没定」的七项：方案在哪

| 项 | 方案 | 位置 |
|---|---|---|
| 机器之间的传输 | 仍用 ssh，换成一个 `ssh <目标> workriver link` 子进程里的一条双向管道。待发的东西不另存：就是库里对方还没拉走的行，重连后从游标续 | [code.md](code.md) 第 4 节 |
| 人的输入怎样到达并落库；未送达 | 写成页面机器的 `message` / `decision`，同步过去，对方照做后回 `receipt`。未送达 = 还没有回执 | [data.md](data.md) 第 5.3 节 |
| 表结构 | 同步表按归属分两类，另有几张不同步的本机表；UUIDv7 主键；`owner`、`rev`；显示编号在所属对象内计数 | [data.md](data.md) 第 1 到 4 节 |
| 分支线的形状和命名；任务编号 | `line`；任务按 intent 计数，显示为 `i12#7` | 本文第 2、4.3 节；[data.md](data.md) 第 2 节 |
| 会话恢复 | 先试 harness 的恢复，不行就开新会话；都靠 `workriver brief` 从库里生成接手说明 | [runtime.md](runtime.md) 第 6 节 |
| 页面机器的接管 | `hub` 表的 `epoch`；正常接管先核对待办再转移归属；强制接管后旧机器未同步的项目级改动进 `orphan` 列表，由人逐条处理，不自动合并 | [data.md](data.md) 第 6 节 |
| 模型分工 | 规则在项目上（`staffing`），能力在机器上（`machine_harness`）；委派时和启动 agent 时各检查一次 | [runtime.md](runtime.md) 第 7 节 |

## 9. 任务书第一节里有问题或互相矛盾的地方

下面每条都没有悄悄改：写明冲突在哪、本设计怎么处理、要不要用户定。

1. **「每行只有归属机器能写」（12）对「人在页面机器上回答 gate、审批」（3、7、19）。**
   gate 和审批的行归 team 所在机器，页面机器不能写。本设计：人的输入是页面机器自己的行
   （`decision`），对方照做。代价要知道：**人的回答在同步到之前不生效**；team 所在机器掉线时
   答了也只是「未送达」。
2. **「项目级的行归属页面机器」（18）对「归属机器才能写」（12）在接管时。** 接管必须把归属
   转给新机器，这是 12 的唯一例外。本设计用 `hub.epoch` 界定谁有权转移。
3. **「同步接收时只接受发送方自己归属的行」（12）对「地点的能力和权限同步到所有机器」（1）。**
   连接只在页面机器和各机器之间，又不许转发，所以机器 B 归属的行（它的能力、它的 team）
   到不了机器 C。本设计严格按 12：项目级的行（含地点权限）到所有机器；B 的能力只到页面机器。
   C 用不到它们；新页面机器接管后直接向各机器取。若用户要「真的每台都有」，就得允许页面机器
   转发别人的行，12 要放宽。**推荐维持现状。**
4. **能力是机器的，不是地点的（1）。** 装了哪些 harness、额度多少，同一台机器的每个目录都
   一样。本设计存成 `machine_harness`，在每个地点处显示；地点自己只有权限。
5. **「team 掉线后在本机继续自主执行」（6）对「审批仍由人在页面上答」（7）。** 掉线期间
   team 一遇到审批或 gate 就停在那里，直到连上。自主执行的范围实际由地点的审批方式决定：
   `auto` 的地点能走得远，`ask` 的地点很快会停。这不是能设计掉的，只能让人在委派时看得见。
6. **「manager 合并」（4）对「不替 team 推、不要求推」（6）和「有的地点禁止 push」（1）。**
   合并在页面机器的检出里做，分支却在 team 的机器上。没推送时 manager 只能经 ssh 从 team 的
   目录取，team 掉线就合并不了。更大的问题在后面：合并后的主干只在页面机器的检出里，
   **别的 team 要基于新主干继续，得有地方取**。如果谁都不许 push，team 的机器又连不回页面机器，
   就取不到。见未决问题 3。
7. **「team 整体只在一台机器上」（2）对「实现和审查用不同家的模型」。** 审查方必须在同一台
   机器上可用。那台机器没装另一家或额度用完时，只能等或接替，不能从别的机器借一个审查者。
8. **「manager 随页面服务启动和停止」（18）对「一个项目一个 manager」（1）。** 十个项目就是
   十个常驻的 agent 进程（每个几百 MB）。见未决问题 4。
9. **「长期规则用本机的 memriver，按项目目录存，不能跨机器」（10）对「接管」（18）和「没有
   登记目录的项目」（18）。** 接管后新机器上的 manager 没有原来的规则；页面机器上没有检出的
   项目，manager 没有项目目录可存规则。本设计不解决（本阶段不建表是用户定的），只在正常接管
   的核对里加一步：让旧 manager 把仍然有效的规则写进一条 `todo`，新 manager 读到后存进自己的
   memriver。强制接管时这一步没有。
10. **「给人看的编号在所属对象内计数」（11）对两边都接管的情况（18）。** 两台各自为页面机器
    时会给不同的 intent 分同一个编号。本设计：赢的一方保留，输的一方的改动进 `orphan`，
    重做时得到新编号。编号可能因此变，要知道。
11. **「页面要能给 agent 发话」（19）对上一版的「页面不指挥 worker」。** 没有终端之后，人唯一
    能碰到 worker 的地方就是页面。本设计允许人给任何 agent 发话和停止它的回合；agent 之间
    仍然只有 teamlead 指挥自己的 worker。
12. **「任务结束强制写 handoff」（9）没有说 gate。** gate 是人回答的，本设计不要求人写
    handoff；人的回答（通过 / 不通过和说明）就是它的交付物。

## 10. 未决问题（需要用户决定）

| # | 问题 | 推荐 |
|---|---|---|
| 1 | Claude 的接法：A Rust sidecar 直连 `claude` 的双向 JSON 流（按能力握手），还是 B 整个 sidecar 用 Node / TS 加官方 Agent SDK | **A，以 N0 的结果为条件**。不加 Node，一种 sidecar，现有 Rust 宿主和它的关闭保证留下；风险是控制帧没有文档，用能力握手变成启动时明确失败。守护进程只认 sidecar 协议，所以以后可换（[runtime.md](runtime.md) 第 3.2 节） |
| 1b | 这个选择什么时候必须定 | **N2 开工前**。两种选法都只有一种 sidecar（选 B 时 Codex 的适配也用 TS 写，不留两种并存），所以 sidecar 用哪种语言写不能边做边定。N0 先做 |
| 2 | 第三方机器的行要不要到每台机器（第 9 节第 3 条） | **不要**，严格按「只接受发送方自己的行」 |
| 3 | 合并后的主干怎样到达各 team（第 9 节第 6 条） | 地点的推送权限分三级（`none` / `branch` / `any`，已在表里）。**页面机器上的地点默认允许推主干**，manager 合并后推到共同的远端，各 team 从远端取。项目完全没有远端时，要求各机器能 ssh 到页面机器，teamlead 自己从那里取 |
| 4 | manager 何时启动 | **按需**：页面服务启动时不全部拉起；项目第一次有事（人发话、有要 manager 处理的同步变更）时启动，空闲的留着不关。用户原话是「随它启动和停止」，这里放宽了「启动」 |
| 5 | 合并前要不要人确认 | **默认要**（`project.merge_confirm = human`），可按项目改成 manager 自己合并 |
| 6 | 审查轮数上限的默认值和到上限后的处理 | **3 轮**；到了以后再开审查前要人回答一个 gate。现有代码里没有上限，只有统计 |
| 7 | 模板库（按模板摆放一个 unit 的步骤）要不要带过来 | **首版不带**。分支线的规则固定为「审查通过才能提合并」，步骤由 teamlead 自己排。需要时再作为 teamlead 的指引内容加回 |
| 8 | `workriver ask`（临时 agent 代答问题）和讨论 | **不带**。人直接和 teamlead 对话；agent 之间的问题走发话 |
| 9 | 机器负载监控（`server/machines/metrics/`）、页面性能日志 | **首版不带**，跑通后再说 |
| 10 | 人能不能在非页面机器上用命令行写入 | **不能**（人的行归页面机器）。在别的机器上只读 |
| 11 | agent 的对话日志保留多久 | 首版**不清理**，放在实例目录里；跑起来后按实际大小再定 |
| 12 | teamlead 换 harness（额度用完时） | 按 `staffing.when_exhausted`：默认 `pause`（等），与用户此前「额度用完就暂停，不换模型」一致 |
| 13 | 本设计文档用中文写在 `docs/design/` 下，而仓库规则是该目录只放英文 | 按任务书用中文。确认后并入正式规格时译成英文 |

## 11. 分段实施

每段有自己的分支，单独审查，结束时能独立运行。每段的审查都对照 [code.md](code.md) 第 6 节。
N0 和 N1 同时开始；N2 等 N0 的结论。

### N0 Claude 接法的验收（不产出产品代码）

用真实订阅跑 [runtime.md](runtime.md) 第 3.3 节的十项，A、B 各做一个最小探针。

验收：十项各有结果（通过 / 不通过 / 行为是什么）和证据；用户据此定未决问题 1。

### N1 表、规则、命令行（单机，没有 agent 运行时）

`workriver-model`、`workriver-store`、`workriver-rules`、`workriver-serve` 的本机 API、
`workriver` 的 `cli/` 和 `node/`。主体用测试令牌扮演（人、manager、teamlead、worker、
盲审 worker）。

验收（都由脚本经真实的二进制和命令行走）：

1. 建项目、登记地点、建 intent、委派、建 team、建分支线和任务、交付、审查、finding 的三种决定、
   修复、gate、合并请求、合并、intent 完成。
2. 没有 handoff 的交付、提合并请求、结束 intent 都被拒绝。
3. 审查到上限后不答 gate 不能再开审查。
4. 接替：X 被放弃后它的合并请求被退回；分出：新 intent 带 `split_from`。
5. 第 5 节权限表的每一格都有一条测试，期望值由表生成。
6. 写入只有 store 的一个函数（测试扫描源码里的写语句）；每次写入恰有一条变更记录。
7. `workriver brief` 对三种角色的输出包含 [runtime.md](runtime.md) 第 6.3 节列的每一项。
8. 显示编号：`i12#7`、`wr/i12#7` 解析与格式化；同一 intent 内任务编号连续。

### N2 agent 运行时（单机，Codex）

`workriver-agents`（sidecar 协议、sidecar、Codex 适配、残留进程）、令牌与唯一的鉴权入口、
`workriver agent …`、反应、审批经 `decision`、会话恢复。同时交付与语言无关的 sidecar 协议测试。

验收（脚本化的 Codex 走全部；真实 Codex 走第 1、4、5 项）：

1. 委派后 teamlead 自动启动，首条提示含 `brief`；teamlead 用命令启动 worker、发话、读、关闭。
   把任务交给不在 `agent` 表里的名字被拒绝。
2. agent 的命令带令牌被认成那个 agent；不带令牌、带已关闭或上一代 agent 的令牌被拒绝；
   sidecar 的令牌只能连 `/api/sidecar`；人、agent、sidecar 走的是同一段鉴权代码。
3. 审批：出现 → `approval` 行 → 人用命令回答 → agent 继续 → 回执。agent 回答被拒绝。
4. 杀掉 teamlead 的 sidecar：自动恢复（先 `resume`，失败则新会话 + `brief`），intent 继续。
   守护进程重启：agent 不断，重新连上。
5. 关闭后没有标记的进程残留；故意留一个，能列出并由人关闭。
6. 人的消息在 agent 忙时不丢，空闲后交付，有回执。
7. 源码里没有轮询 sidecar 的定时器，没有 Unix socket 和 `host.key`。
8. sidecar 协议测试通过；守护进程重启后 sidecar 自己重连并报当前状态。

### N3 页面（单机）

`workriver-serve` 的页面服务，`frontend/web` 按 [code.md](code.md) 第 1.1 节重排。

验收（浏览器里，真实 Codex）：

1. 侧边栏「项目 → intent」，等人的 intent 有标记并排在前。
2. 在页面上完成 N1 的第 1 项里所有属于人的动作：说需求、回答 gate、决定 finding、确认合并。
3. 审批卡出现并能回答；看得到 teamlead 和 worker 的输出；能给它们发话和停止回合。
4. 任务详情、代码差分、附件点进去才加载。
5. 残留进程列表和关闭。
6. 三种语言的界面文字齐全。

### N4 Claude 与模型分工

`adapter/claude/`（按 N0 的结论）、`staffing` 的两处检查、额度状态。

验收：

1. 真实 Claude 重跑 N2 的第 1、3、4、5 项和 N3 的第 3 项。
2. `review_differs`：用和实现者同一家的 harness 启动审查被拒绝，并说出该用哪家。
3. 额度用完（用脚本化的 harness 模拟）：`when_exhausted = pause` 时任务停着并显示恢复时间。
4. `site list` 标出缺审查方的地点；委派到那里需要人确认。

### N5 两台机器：连接与同步

`workriver-link`、`workriver-sync`、现取、`machine` / `site` 的登记页面。

验收（两台真实机器，或一台机器上两个数据目录经 `ssh localhost`）：

1. 登记机器 B 和它上面的地点；B 的能力出现在页面上。
2. 从提需求到委派（到 B）、执行、gate、合并走通：即第 6.1 节的全程。
3. 人在页面上的回答在 B 上生效，页面上「未送达」先出现后消失。
4. 版本不一致时停止同步，页面显示两边的版本；升级后恢复。
5. B 上的差分、附件、agent 输出能在页面上看；B 掉线时显示「暂时看不到」。
6. 归属：页面机器试图发一行 `owner` 是 B 的行，B 拒绝（测试直接构造）。机器的令牌只能用
   `/api/peer`；没有令牌或令牌不对的连接被拒绝。
7. 删掉 B 的游标后整表重发，结果与之前相同。

### N6 掉线、接替、分出、接管

验收（N5 的环境）：

1. 断开连接 10 分钟：B 上 team 继续干活并交付任务；这期间人的输入显示未送达；连上后两边
   补齐，状态与不断线时一致。
2. 接替：B 掉线时把 intent 接替到 A；B 回来后旧 team 自己停下，它的合并请求被退回。
3. 分出：从进行中的 intent 分出一个到另一台机器。
4. 正常接管：B 接管页面；manager 先核对待办；之后页面在 B 上，A 的页面显示「已被接管」。
5. 强制接管：A 断开时 B 接管；A 回来后它未同步的项目级改动出现在 B 的列表里，可重做或丢弃。
6. 两边都接管：连上后按规则只剩一台页面机器，另一台的改动进列表。

**终点**：N6 通过，即「两台机器上从提需求到委派、执行、gate、合并走通，加上掉线和恢复」。

## 12. 写本文时核对过什么

- 现有代码（`main` 的 `a7f5f12`）：`App` 的 51 个字段（`server/app/mod.rs:38-165`）；
  `server/` 非测试代码 264 处 `.lock()`、全部非测试代码 25 处 `sleep(`；事件表只有
  `events` 和 `format` 两张；`Body` 67 种；现有传输是 `ssh -N` 加 `-L` / `-R`
  （`runtime/ssh.rs`、`follow.rs`、`server/http/mod.rs` 的 `machine_router`）；待发消息在
  内存的 `App.held`；审查轮数现在只统计、不限制（`planning/took.rs`）；合并没有硬性 gate；
  交付现在不要求说明（设计类任务除外）。
- 托管实现：`docs/design/hosted-agent.md` 和 `feat/i31-arch-r4` 上的 `runtime-r4.md`。
- Claude 的接法：附件里的调研报告，加用户 11-30 追加的三项决定（sidecar 用 HTTP + WebSocket、
  身份统一为令牌、Claude 的候选改为 A / B）。本文没有重做探针，也没有跑任何模型。
- 没有核对的：Claude 两条路在真实订阅下的行为（N0）；`ssh <目标> workriver link`
  这种管道在长时间空闲、机器睡眠后的表现（N5 开头先做一个半天的探针）。

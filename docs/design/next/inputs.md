# next（第 2 版）：人的输入——gate、审批、对 agent 的操作

主文档是 [README.md](README.md)。人只能在页面机器上写入。人的输入要作用在别的机器归属的
行上，所以不能直接改。本文定 gate、审批、对 agent 的操作这三样各自怎么做。对话是第四样，
在 [chat.md](chat.md)。四样各有自己的表、目标写法、处理代码和结果的含义，共用的只有
第 1 节的做法。

## 1. 共用的做法：一行输入，一行结果

1. 人在页面上操作 → 页面机器在**项目流**里写一行输入（`owner = hub`）。
2. 同步到目标所在的机器。
3. 目标机器**在自己的一个事务里**：核对目标现在的状态 → 执行 → 写一行结果。
   执行和结果同时提交。一条输入只有一行结果（结果表的主键就是输入的 `id`）。
4. 结果同步回页面机器。

| | 含义 |
|---|---|
| 未送达 | 输入还没有结果。目标机器掉线时页面写明「〈机器〉掉线」 |
| 已执行 | 结果是这样东西自己的「成功」取值（各节定义） |
| 失效 | 结果是 `void` 加原因。目标已经不是人看到时的样子 |

- **每条必有结果**：已执行，或失效并附原因。没有第三种，也没有悄悄丢掉。
- **顺序**：重连时先收齐并落实项目级状态，再按人写下的顺序逐条处理
  （[data.md](data.md) 第 5.4 节）。
- **作废**：人只能作废还没有结果的输入。作废是页面机器改自己那一行（`voided_at`）。
  目标机器处理到这条输入时，看到它已作废，就写结果 `void`，原因「已被作废」。
  输入已有结果时页面不提供作废。目标机器在线时输入几十毫秒就被处理，作废实际只对
  「对方掉线、我答错了」有用。
- 目标在页面机器本机时走同一条路，只是不经过同步。
- 核对用的是本机当前的状态，所以迟到的输入不会作用到已经变了的目标上。

需要目标机器对外做事的（把回答交给 harness、停一个回合），结果还多一种取值 `unknown`：
已经交出去，但没等到确认（sidecar 或守护进程中途退出）。`unknown` 不自动重做，
页面显示「结果未知」，由人看现状决定要不要再做一次。

## 2. gate

gate 是只有人能做的任务（`task.kind = gate`）。它到 `waiting` 时在频道里以系统消息露出，
侧边栏该 intent 标「等你」。

**输入：`gate_answer`**（项目流）

| 列 | 说明 |
|---|---|
| `task_id` | 目标：哪个 gate |
| `result` | `pass` / `fail` |
| `text?` | 人写的说明。`fail` 时必填 |
| `voided_at?` | |

**谁处理**：gate 所在机器（team 的机器）上的 gate 处理代码。

**核对**（同一事务）：

| 现状 | 结果 |
|---|---|
| gate 是 `waiting`，intent 没有被放弃，team 没有停 | 执行 |
| gate 已经 `answered` | `void`：「已由另一条回答完成」 |
| gate 是 `dropped`，或 intent 已放弃 / team 已停 | `void`：「gate 已取消」/「intent 已放弃」 |
| gate 还在 `todo`（前置任务没完） | `void`：「gate 还没开始等人」 |
| 输入已作废 | `void`：「已被作废」 |

**执行**：`task.state = answered`，`task.result`，`task.answer_id = 这条回答`；在该 gate 的
任务线程里发一条系统消息 @teamlead（内容是结果和人的说明）。

**结果：`gate_result`**（机器流）（`answer_id` 主键，`outcome`：`applied` / `void`，`reason?`）

**过时怎么判**：只看 gate 当前是不是 `waiting`。一个 gate 只被回答一次，所以不需要再绑定
版本。

**gate 的其它状态**：前置任务被放弃使 gate 永远等不到时，teamlead 把 gate 标为 `dropped`
（或改它的前置）。人不直接改 gate。

## 3. 审批

审批是 harness 请人放行一个操作。agent 所在机器的 sidecar 报上来，守护进程写一行。

**请求：`approval`**（机器流）

| 列 | 说明 |
|---|---|
| `agent_id` `generation` `request` | 目标的全名：哪个 agent、哪一代、sidecar 给这条请求的键。三者唯一 |
| `turn?` | 发出请求的回合；主回合结束后才来的请求为空 |
| `source?` | harness 的子 agent 发的请求：它的标识 |
| `kind` | 例如 `tool`、`question` |
| `summary` | 一两行：什么工具、什么命令 |
| `why?` | harness 给的原因和原因的种类（hook、规则、分类器） |
| `shape` | `options`（给出的选项，JSON）/ `form`（结构化的提问，JSON） |
| `state` | `pending` / `settled` |
| `settled_how?` | `answered` / `withdrawn`（harness 自己收回）/ `gone`（agent 关闭或换代） |

整条请求（完整的命令、差分）在 sidecar 的文件里，打开审批卡时现取。

**输入：`approval_answer`**（项目流）

| 列 | 说明 |
|---|---|
| `approval_id` | 目标。它已经带着 agent、代次、请求键 |
| `option?` | `shape = options` 时选的那一项 |
| `answer?` | `shape = form` 时的回答，JSON，按请求里的提问逐项对应 |
| `voided_at?` | |

**谁处理**：agent 所在机器的审批处理代码，经 sidecar 交给 harness。

**核对**：

| 现状 | 结果 |
|---|---|
| `approval.state = pending`，agent 仍是那一代，sidecar 说这条请求还开着 | 交给 sidecar |
| 请求已 `settled` | `void`：「已有回答」/「harness 已收回」/「agent 已关闭或重启」 |
| 选项不在请求给的选项里，或 `answer` 对不上提问 | `void`：「回答与请求不符」 |
| 输入已作废 | `void`：「已被作废」 |

**执行**：守护进程把回答交给 sidecar，用这条回答的 `id` 作幂等键。sidecar 先把
「已接单」写进自己的日志，再写给 harness，再记「已写出」。同一个键再来只回第一次的结果，
不写第二次。

**结果：`approval_result`**（机器流）（`answer_id` 主键，`outcome`，`reason?`）

| `outcome` | 含义 |
|---|---|
| `delivered` | 已写给 harness。不保证 harness 照做了，只保证交到了 |
| `void` | 见上表 |
| `unknown` | sidecar 接了单，但没有「已写出」的记录就断了 |

同一事务里 `approval.state` 改为 `settled`（`answered`）。

**过时怎么判**：靠目标的全名（agent、代次、请求键）。agent 重启后请求键从头编也不会撞：
代次不同。最后一道核对在 sidecar：它只回答自己这一代、仍然开着的请求。

**断线期间**：一直等。不加超时，不自动拒绝，workriver 不替人回答。agent 不替别的 agent 回答。

**没有审批卡的拒绝**：Claude 的分类器单次拒绝不发请求，只发一条通知
（[runtime.md](runtime.md) 第 4.3 节）。它不产生 `approval` 行，只在 agent 的输出里和频道的
系统消息里显示原因。人想放行，就在线程里告诉 agent 怎么做。

## 4. 对 agent 的操作

没有终端之后，人要能在页面上停一个回合、关一个 agent、清残留进程。目标可能在别的机器上。
（teamlead 对自己的 worker 做同样的事是本机命令，不走这里。）

**输入：`agent_order`**（项目流）

| 列 | 说明 |
|---|---|
| `kind` | `cancel`（停当前回合）/ `close`（关闭）/ `resume`（恢复已停的）/ `sweep`（结束残留进程） |
| `agent_id` `generation` | 目标 |
| `turn?` | `cancel` 必填：人点的时候看到的那个回合 |
| `processes?` | `sweep`：要结束的进程（pid、启动时间、标记），照页面列表原样带上；空表示该 agent 的全部残留 |
| `voided_at?` | |

**谁处理**：agent 所在机器的 agent 运行时模块。

**核对与执行**：

| `kind` | 执行的条件 | 否则 |
|---|---|---|
| `cancel` | agent 仍是那一代，当前回合就是 `turn`，回合还在进行 | `void`：「那个回合已经结束」/「agent 已重启」 |
| `close` | agent 仍是那一代，还没关闭 | `void`：「已关闭」/「已重启」 |
| `resume` | agent 是 `stopped`，代次没变 | `void`：「已在运行」/「已关闭」 |
| `sweep` | 每个进程发信号前重新核对身份（[runtime.md](runtime.md) 第 5 节） | 对不上的逐个记进结果 |

**结果：`agent_order_result`**（机器流）（`order_id` 主键，`outcome`，`detail?`）

| `outcome` | 含义 |
|---|---|
| `done` | 已做。`cancel`：回合确实以取消结束；`close`：关闭结果已写进 `agent.close_outcome`；`sweep`：`detail` 列出每个进程是已结束、还活着还是无法核实 |
| `void` | 见上表 |
| `unknown` | 已交给 sidecar，没等到确认 |

`cancel` 的结果以回合实际的结局为准：中断的回执成功不等于回合被取消了（回合可能刚好
已经写完），这时结果是 `void`：「回合已自己结束」。

## 5. 不是输入的

- **放弃 intent、接替、分出、委派、重试启动**：改的是项目流里 `intent` 自己那一行。
  目标机器对它的反应（停 team、启动 team）是项目级状态的落实，不是「输入」，没有结果行；
  落实得怎样看 `team` 的行。
- **合并**：manager 写 `merge`。team 所在机器不需要回结果。
- **人对 finding 的意见、请 teamlead 做什么**：在频道里说。
- **推送被拦**：harness 的普通审批（第 3 节），或项目自己的规则里约定的 gate。

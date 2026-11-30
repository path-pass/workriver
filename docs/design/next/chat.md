# next（第 2 版）：对话——频道与任务线程

主文档是 [README.md](README.md)。对话是一个独立的模块（`workriver-chat`）。它对外只有
第 4 节那一组接口；任务规则、agent 运行时、页面、命令行都只经这组接口用它，不碰它的表。
首版只有一种实现：本机 SQLite 加现有的同步。不做可插拔的框架。

## 1. 形状

| | 是什么 | 谁在里面 | 负责人 |
|---|---|---|---|
| **项目频道** | 每个项目一个 | 人、manager | manager |
| **intent 频道** | 每个 intent 一个，委派后可用 | 人、manager、该 intent 的 teamlead 和 worker | teamlead |
| **任务线程** | 每个任务一个，挂在它的 intent 频道下 | 同 intent 频道 | teamlead |

- 一个频道就是一条线。没有「回复挂在某条消息上」，没有待回复的跟踪。
- 线程只有任务线程这一种。任务的说明、worker 的提问、交付通知、finding 都在它的线程里。
- 频道和线程不用建：项目频道由项目 `id` 指代，intent 频道由 intent `id` 指代，线程由任务
  `id` 指代。没有频道表，没有成员表；谁在里面由角色算出（第 5 节）。
- 模块自己不认识「任务」「intent」：它只见三种不透明的位置
  `Place::Project(id)`、`Place::Intent(id)`、`Place::Thread { intent, thread }`。

## 2. 消息

**`message`**（写的人在页面机器上 → 项目流；agent 写的 → 它所在机器的机器流）

| 列 | 说明 |
|---|---|
| `project_id` `intent_id?` `thread_id?` | 位置。三种 `Place` 各对应一种填法 |
| `author` | `human`、agent 的 `id`，或 `system` |
| `kind` | `text` / `system` |
| `text` | 正文。Markdown |
| `record_kind?` `record_id?` | 系统消息指向的结构化记录（第 7 节） |
| `voided_at?` | 人作废一条还没送达的消息（[inputs.md](inputs.md) 第 1 节） |

- 只插入。没有编辑，没有删除（作废只对未送达的、人写的消息）。
- **@**：正文里写成 `<@agent:ID>`、`<@human>`；引用任务写成 `<#task:ID>`。页面的输入框里
  像选人一样选中，存进去的是 ID；显示时换成名字和显示编号。命令行里 agent 直接写这种记号
  （通知里给它的就是这种记号，照抄即可）。
- 被 @ 的对象另存一张表，供投递查询：

**`mention`**（`message_id`，`target`：`human` 或 agent 的 `id`）与消息同一事务写入。

## 3. 顺序、投递、已读

### 3.1 顺序由频道的排序机器定

| 频道 | 排序机器 |
|---|---|
| 项目频道 | 页面机器 |
| intent 频道和它的任务线程 | team 所在机器 |

**`chat_order`**（`message_id` 主键，`project_id`，`intent_id?`，`thread_id?`，`pos` INTEGER，
`at_human` INTEGER：这条消息 @ 了人）
由排序机器写（项目频道 → 项目流；intent 频道 → 那台机器的机器流）。`pos` 在一个频道内
（连同它的所有线程）从 1 递增。

- 排序机器自己写的消息：与消息同一事务写 `chat_order`。
- 别的机器写的消息（人在页面机器上发到 intent 频道）：同步到排序机器后，它写 `chat_order`。
- **一条消息有了 `chat_order` 才算进了频道。** 之前页面把它显示在末尾，标「未送达」。
  所以对话的「未送达」有两层，页面用同一个标记：还没排上（没到 team 所在机器）；
  排上了但还没交给被 @ 的 agent（见下）。
- intent 没委派时没有排序机器，它的频道不可用；这时人和 manager 在项目频道里谈它。
- intent 结束或放弃后，它的频道还能读。排序机器在线时还能发，但没有 agent 会被交付。

### 3.2 @ 决定打断谁

| 谁发的 | 带 @ | 不带 @ |
|---|---|---|
| 人 | 交给被 @ 的 agent | 交给负责人（项目频道：manager；intent 频道和线程：teamlead） |
| agent | 交给被 @ 的 agent；`<@human>` 让该 intent（或项目）标「等你」 | 只是发在频道里，谁也不打断 |
| 系统消息 | 按第 7 节各自写明的对象 | |

「交给」的意思是：那个 agent 空闲时，把这条消息作为一次提示发给它。它正在一个回合里就等
回合结束，**不打断正在进行的回合**（停回合是另一个明确的操作，[inputs.md](inputs.md) 第 4 节）。
交付时提示的开头写明谁说的、在哪个频道或线程、消息的 ID，以及「此前还有 N 条你没读过，
用 `workriver chat read` 看」。别人写的正文经 `quote` 包起来。

**指示的效力**写在提示的开头，也写在指引里：人的话对所有 agent 是指示；teamlead 的话对
自己的 worker 是指示；manager 的话对 teamlead 是项目级的安排；worker 的话只是提问和报告。

### 3.3 投递记录

**`chat_delivery`**（`message_id`，`agent_id` 联合主键；写在该 agent 所在机器的机器流）

| 列 | 说明 |
|---|---|
| `generation` | 交给了哪一代 |
| `state` | `delivered` / `answered` / `no_reply` / `unknown` / `void` |
| `reason?` | `void` 的原因：agent 已关闭、intent 已放弃、消息已作废、盲审期间不可见 |

| 页面显示 | 条件 |
|---|---|
| 未送达 | 还没有 `chat_order`，或该交付的 agent 还没有 `chat_delivery` |
| 已送达 | `delivered`：已作为提示交给 agent，它的回合还没结束 |
| （无标记） | `answered`：那个回合里 agent 在同一个频道或线程发过言 |
| **已读未回** | `no_reply`：那个回合结束了，agent 没有在同一个频道或线程发言 |
| 结果未知 | `unknown`：交给 sidecar 后没等到确认。不自动重发；人可以再 @ 一次 |
| 失效 | `void` 加原因 |

- 「已读未回」只是如实标出，不追。人看到了再问一次。
- agent 的发言只有 `workriver chat post` 这一种方式。**不从 agent 的输出里自动摘录。**
- 交付用消息的 `id` 作幂等键（同 [inputs.md](inputs.md) 第 3 节的做法）。
- 回合结束的判定来自 sidecar 的通知。agent 自己开始的回合（没有人发话）不算
  （[runtime.md](runtime.md) 第 4.2 节）。

### 3.4 人的已读

**`chat_read`**（项目流）（`project_id`，`intent_id?`，`thread_id?`，`upto`：读到的 `pos`）

- 侧边栏的「等你」和未读数用它算：`chat_order` 里 `at_human = 1` 且 `pos > upto` 的行数，
  走部分索引，不扫消息表（[perf.md](perf.md) 第 3 节）。
- 只有人有已读位置。agent 的「读没读」看 `chat_delivery`；`workriver chat read` 不留记录。

## 4. 对外的接口

模块对外只有这些。类型写成 Rust 的样子是为了说清边界，不是实现。

```rust
/// 调用者算好的可见范围。模块只照它过滤，不自己判断角色。
struct Scope { who: Author, places: Vec<PlaceFilter> }

trait Chat {
    /// 发一条。返回消息的 id。检查：who 在 scope 里能不能在这个 place 发。
    fn post(&self, scope: &Scope, place: Place, text: &str, record: Option<RecordRef>) -> Result<MessageId>;

    /// 按频道或线程读，按 pos 排序，分页。带上每条的投递状态。
    /// 长消息只带开头；全文用 full 取。
    fn read(&self, scope: &Scope, place: Place, before: Option<Pos>, limit: u32) -> Result<Page>;
    fn full(&self, scope: &Scope, message: MessageId) -> Result<Message>;

    /// 一个 agent 该被交付而还没交付的消息，按顺序。
    fn pending_for(&self, scope: &Scope, agent: AgentId) -> Result<Vec<Message>>;

    /// 投递标记：已交给 agent；它的那个回合结束了；交付失效。
    fn mark_delivered(&self, message: MessageId, agent: AgentId, generation: u32, outcome: Delivered) -> Result<()>;
    fn mark_turn_ended(&self, agent: AgentId, generation: u32) -> Result<()>;

    /// 人的已读位置。
    fn mark_read(&self, scope: &Scope, place: Place, upto: Pos) -> Result<()>;

    /// 作废一条还没送达的消息（只有人，只对自己写的）。
    fn void(&self, scope: &Scope, message: MessageId) -> Result<()>;

    /// 订阅 scope 内的新消息、排序、投递状态的变化。
    fn subscribe(&self, scope: &Scope) -> Subscription;

    /// 未读和「等你」的计数，给侧边栏。
    fn unread(&self, scope: &Scope) -> Result<Vec<Unread>>;
}
```

模块内部还有一件事不对外：收到别的机器写的消息时，如果本机是那个频道的排序机器，
给它写 `chat_order`。这是模块自己对变更通知的反应。

**模块拥有的状态**：`message`、`mention`、`chat_order`、`chat_delivery`、`chat_read`
五张表，别无其它（没有内存里的队列）。它经存储层的写入函数写这些表；别的模块的代码里
不出现这五个表名，有一条测试守着。

**谁通过它做什么**

| 调用者 | 用哪些 | 做什么 |
|---|---|---|
| 页面服务 | `read`、`post`、`mark_read`、`void`、`subscribe`、`unread` | 人看、人说、未读、局部刷新 |
| 命令行（经本机 API） | `post`、`read` | agent 发言和回看 |
| 任务规则 | `post`（系统消息） | 交付、gate、finding、合并请求、handoff 的露出；拿回消息 `id` 存进自己的行 |
| 人的输入的处理 | `post`（系统消息） | gate 被回答、审批的结果 |
| agent 运行时 | `pending_for`、`mark_delivered`、`mark_turn_ended` | agent 空闲时取该交给它的消息，经 sidecar 发出后标记 |
| 权限 | 构造 `Scope` | 见第 5 节 |

## 5. 谁看得到、谁能说

`Scope` 由权限模块从库里算（[README.md](README.md) 第 5 节），模块的 `read`、`pending_for`、
`subscribe`、`unread` 用同一个过滤函数。所以列表、直接读、订阅、交付四条路不会各有一套规则。

| 谁 | 项目频道 | intent 频道 | 任务线程 |
|---|---|---|---|
| 人 | 读、发 | 读、发 | 读、发 |
| manager | 读、发 | 本项目的：读、发 | 读、发 |
| teamlead | 只能发 intent 结束的 handoff（一条系统消息）；不能读 | 自己的 intent：读、发 | 读、发 |
| worker | — | 自己的 intent：读、发 | 读、发 |
| **盲审 worker**（盲审任务交付前） | — | — | **只有自己任务的线程**：读、发 |

盲审 worker 的范围：`places` 里只有它那个任务的线程。别的线程里即使有人 @ 它，也不交付
（记 `void`：「盲审期间不可见」），发的人看得到这个结果。交付后它成为普通 worker。

## 6. 任务线程里有什么

| 内容 | 谁发 | 形式 | 交给谁 |
|---|---|---|---|
| 任务的说明 | 建任务时系统发 | 系统消息，指向任务 | 任务有 agent 时 @ 它 |
| teamlead 给 worker 的话 | teamlead | 文本，@worker | worker |
| worker 中途的提问、报告 | worker | 文本，@teamlead | teamlead |
| 交付 | worker 的 `task deliver` | 系统消息：交付说明，指向任务 | @teamlead |
| finding | 审查任务交付时系统逐条发 | 系统消息，指向 finding | 随交付一起 @teamlead |
| finding 的决定 | 系统 | 系统消息 | 不 @ |
| gate 开始等人 / 被回答 | 系统 | 系统消息，指向 gate | 等人时 `<@human>`；回答后 @teamlead |

原来的 `agent prompt` 就是「在线程里 @worker」。没有另一条给 agent 发话的路。

## 7. 系统消息

交付、gate、审批、合并仍然是各自的结构化记录。频道里的系统消息只是把它们露出来：
`kind = system`，`record_kind` 和 `record_id` 指向那条记录，`text` 是给人和 agent 读的一句话。
页面按 `record_kind` 把它画成卡片（审批卡、gate 表单、合并请求），数据从那条记录读。

| 记录 | 发在哪 | @ 谁 |
|---|---|---|
| 任务交付（一句交付说明） | 任务线程 | teamlead |
| 分支线结束的 handoff | intent 频道 | manager |
| intent 结束的 handoff | 项目频道 | manager |
| 合并请求 | intent 频道 | manager |
| 合并结果（已合并 / 退回和原因） | intent 频道 | teamlead |
| gate 等人 | 任务线程 | 人 |
| 审批等人 | 发请求的 agent 当前任务的线程；没有任务时在 intent 频道（manager 的在项目频道） | 人 |
| 审批的结果、分类器的拒绝 | 同上 | 不 @ |
| agent 停了、恢复了、等额度 | intent 频道 | teamlead 停了时 @manager |
| intent 被放弃、被接替 | intent 频道 | teamlead |

**handoff 就是消息**：任务、分支线、team 的行不存 handoff 的正文，只存那条消息的 `id`
（`delivery_message_id`、`handoff_message_id`）。任务交付只要一句交付说明；分支线结束和
intent 结束必须有 handoff，没有就拒绝结束、拒绝提合并请求。产品只检查「有这条消息、
正文不为空」，不检查写得够不够。

## 8. 后端的范围，和不做的

**做**：消息表；按频道和线程读；@ 投递给空闲的 agent；「未送达」「已读未回」；人的已读位置；
系统消息；订阅。

**不做的聊天功能**（首版都没有，也不为它们留接口）：

- 表情回应
- 编辑消息、编辑历史、删除消息
- 私聊（两个人或两个 agent 之间不在频道里的对话）
- 搜索
- 在线状态
- 「正在输入」
- 推送通知（浏览器、手机）
- 多端（同一个人在几处的已读同步）
- 回复挂在某条消息上、待回复跟踪
- 置顶、收藏、提醒
- 建频道、归档频道、拉人进频道
- 从 agent 的输出里自动摘录发言
- 消息里的可选项按钮（第 1 版的 A2UI 选项）：人要选就用文字答，或者用 gate

## 9. 界面

现有 `frontend/web/src/conversations/` 是 1 874 行（含测试）。逐个看过导出的组件后的判断：

| 现有 | 能不能用 |
|---|---|
| `Manager.tsx` 的 `Box`（输入框：草稿、发送、拖放和粘贴文件） | 能用。要加 @ 选人和选任务 |
| `Turns.tsx` 的 `Mine` / `Theirs` / `Head`（一条消息的两种气泡和抬头） | 能用 |
| `Turns.tsx` 的 `Step`（投递状态的一行字） | 改成四种状态后能用 |
| `Turns.tsx` 的 `Questions` / `ThreadBody` / `ThreadRow`、`Discussion.tsx`、`Rating`、`Question` | 不用：它们是 `workriver ask`、讨论、评分、选项的界面 |
| `content/` 的 `Markdown`、`Prose` | 能用 |

缺的是三样：长列表的窗口化（一个频道几万条时只画看得见的）、向上滚动加载更早的消息并保持
位置、@ 的选择框。前两样是性能基准的硬要求（[perf.md](perf.md) 第 3 节），不该自己写。**建议**：先用现有气泡和输入框搭出频道，列表用一个
只管虚拟滚动的小库（候选 `react-virtuoso`，它带「聊天式倒序加载」的现成做法）；
@ 选择框用已有的 shadcn 的 `popover` 加命令列表。不引入整套聊天组件库：它们自带消息模型和
样式，和这里的系统消息卡片、三种语言、现有主题对不上的地方比省下的多。
加 `react-virtuoso` 这一个依赖要用户同意（主文档未决问题 5）。性能基准见 [perf.md](perf.md)。

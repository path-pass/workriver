# workriver

[English](../README.md)

在自己的机器上同时用很多 coding agent，要紧的事在一个网页上决定。

![浏览器里的 workriver：左边是项目的 intent，中间是一个 intent 的任务图，右边是会话](images/overview.zh-CN.png)

## 解决什么问题

两三个 agent，开几个终端标签页就够了。到了十个、二十个，你就成了在它们之间传话的人，简单的问题也变得难回答：

- 每个 agent 在做什么？哪些在等我？
- 这份工作为什么是现在这样？当初是谁要求改的？
- 哪些分支可以合并了，先合哪个？
- 我合上电脑，这些工作怎么办？

## 它怎么工作

workriver 替你启动 Claude Code 和 Codex，在它们之间、在它们和你之间传递消息，并记下要求了什么、做了什么、发现了什么、决定了什么。

- **一台机器保存数据、提供网页。** 只用你的 Mac 就行，但它睡眠时 agent 会停住。换成一台常开的 Linux 电脑，在它上面运行的 agent 就能一直工作，你在哪里都可以用浏览器打开网页。
- **agent 可以跑在一台或几台机器上。** 你的 Mac、一台服务器，或者都用。其他机器都通过你自己的 ssh 连到常开的那台。代码只通过 git 在机器之间传递。
- **每个项目有一个 manager。** 你把想要的告诉这个 agent。它把要求变成 intent，和你商量先做哪个，并决定分支什么时候可以合并。它从不碰代码。
- **每个 intent 有一个团队。** 一个 intent 是一件工作。它的 teamlead 把工作拆成任务，启动 worker 去实现和审查，处理审查的发现，然后合并。一个团队只在一台机器上。
- **你在网页上做决定。** 「需要你」收集等你处理的事：agent 请你批准的命令、一个问题、只有你能做的一步。你也可以打开任何任务，看当初要求了什么、交付了什么、审查发现了什么，改掉一个决定，或直接给某个 agent 写消息。

除此之外，agent 自己往下做。关掉网页后，只要所在的机器醒着，它们就继续工作。断线的机器恢复连接后，从断开的地方接着来。

## 开始使用

一台配备 Apple 芯片的 Mac 就够了。要用几台机器，或者想让 agent 在 Mac 睡眠时也继续工作，才需要一台常开的 Linux 机器，带 systemd；能继续的只有在它上面运行的 agent。其他机器可以是 Linux（x86_64、ARM64），也可以是配备 Apple 芯片的 Mac。要运行 agent 的机器上，都要先安装并登录 Claude Code 或 Codex。

- **自己动手：**[启动 workriver](getting-started.zh-CN.md) 从一台空的机器开始，直到在 Mac 上做完第一件事，两种装法都有。
- **让 agent 来装：**对你正在用的 agent 说「照 https://github.com/path-pass/workriver/blob/main/skills/workriver-install/SKILL.md 安装 workriver」。

添加机器之前，先读[安全模型](security.zh-CN.md)。你加入的每台机器都能访问 workriver 的全部数据，workriver 也不会把 agent 和它所用的系统账号隔开。它也不做备份：数据目录要你自己备份。

## 从源码构建

[mise](https://mise.jdx.dev) 按 `mise.toml` 里的版本提供 Rust、Node 和 pnpm。程序里包含网页，所以先构建网页。

```sh
(cd frontend/web && pnpm install && pnpm build)
cargo build --release -p workriver
./target/release/workriver --help
```

`frontend/desktop/` 是一个可选的 macOS 应用，用一个窗口打开同一个网页，还没有发布安装包。

## 文档

- [启动 workriver](getting-started.zh-CN.md)：安装、第一件事、升级、排查
- [安全模型](security.zh-CN.md)：谁能做什么，哪些没有防护
- [架构](architecture.zh-CN.md)：有哪些部分，代码在哪里
- [AGENTS.md](../AGENTS.md)：在这个仓库里工作的 agent 要守的规则（英文）

## 许可证

[MIT](../LICENSE)

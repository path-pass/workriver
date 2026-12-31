# 架构

[English](architecture.md)

一页地图，给想弄清 workriver 和它的源码怎么组织的人。完整的设计写给 agent 看，在 [design/next/](design/next/README.md)（英文）。

## 有哪些部分

```mermaid
flowchart TB
  app["应用：浏览器或桌面客户端"]
  subgraph on["常开的机器"]
    data["workriver serve：页面服务 + 数据服务"] --> db[("数据库、附件、代码副本")]
    msA["workriver machine"] --> scA["Sidecar：一个 agent"]
  end
  subgraph other["其他任何一台机器"]
    msB["workriver machine"] --> scB["Sidecar：一个 agent"]
  end
  app -- "127.0.0.1 上的 HTTP" --> data
  msA -- "套接字文件" --> data
  msB -- "套接字文件，经过你的 ssh" --> data
```

| 部分 | 做什么 |
|---|---|
| **应用** | 显示网页。可以是浏览器，也可以是可选的桌面客户端，它是一个打开同一网址的窗口。应用不保存记录。浏览器里会留下你的会话、没发出的草稿和偏好；退出登录只清掉会话 |
| **页面服务**和**数据服务** | 同一个进程 `workriver serve`，在常开的机器上。页面服务负责登录、提供网页，并通知网页有什么变了。数据服务保存所有记录，执行所有规则 |
| **机器服务** | `workriver machine`，在每台运行 agent 的机器上单独一个进程，常开的机器上也有。它在本机启动和结束 agent，转交它们的命令，自己不做任何决定 |
| **Sidecar** | 每启动一个 agent 就有一个小进程。它运行 Claude Code 或 Codex，把消息交给它，并把它做的事写进文件 |

agent 通过 `workriver task deliver` 这样的命令工作。命令先到 agent 所在机器的机器服务，其中写入类的命令由它保存，再按顺序发出。所以断线只会推迟 agent 的工作，不会丢失。数据服务要交给 agent 的东西在数据库里等着，直到那台机器取走。

代码只通过 git 传递。每台机器把自己各条线的提交推送到常开机器上的裸仓库副本，网页从那里读代码。

## 数据在哪里

每台机器有一个数据目录，默认是 `~/workriver-data`。常开的机器上，里面有两个 SQLite 文件（`workriver.sqlite`，以及旁边保存 agent 输出的文件）、附件和代码副本；代码副本可以用一项设置改放到别处。每台机器上，里面都有这台机器自己的记录 `machine.sqlite`、每个 agent 的一个目录，以及远程仓库的克隆。记录不会删除，只会以某个状态结束。

## 代码在哪里

| 位置 | 是什么 |
|---|---|
| `crates/workriver/` | 程序本身：两个服务和命令行 |
| `crates/workriver/src/{projects,work,merges,inputs,delivery,agents,files,access}/` | 每组记录一个模块，规则也在里面。`access` 规定谁能做什么 |
| `crates/workriver/src/store/` | 数据库：服务用到的全部 SQL |
| `crates/workriver/src/{http,views}/` | API 和网页要读的内容 |
| `crates/workriver/src/{machine,link}/` | 机器服务，以及它到数据服务的连接 |
| `crates/workriver/src/cli/` | agent 和你运行的命令 |
| `crates/workriver/guides/` | 告诉 agent 的说明。`workriver guide NAME` 打印其中一份 |
| `crates/workriver-chat/` | 频道、线程和消息 |
| `crates/workriver-sidecar/` | Sidecar，Claude Code 和 Codex 各有一个适配器 |
| `crates/workriver-scan/` | 读取 git，以及代码副本 |
| `crates/workriver-unit/` | 各个 crate 共用的部分：工作单元（unit of work）和各种 id |
| `frontend/web/src/next/` | 网页。它和旧网页共用 `frontend/web/src/` 下的 `content/`、`ui/`、`lib/`、`i18n/`。旧网页的代码还在其余文件夹里，以后会删除 |
| `frontend/desktop/` | 桌面客户端（Tauri） |
| `packaging/` | 安装脚本，以及构建发布包的脚本 |
| `skills/` | 给你手动启动的 agent 看的说明：`workriver-install` 用来安装、加入机器和升级，`workriver-recover` 用来恢复 |

程序依赖另外四个 crate。`workriver-chat` 依赖 `workriver-unit`。其余三个不依赖这个仓库里的任何 crate。

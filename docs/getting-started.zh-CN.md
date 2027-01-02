# 启动 workriver

[English](getting-started.md)

workriver 有两种装法。

- **只用一台 Mac。** 它保存数据、提供网页，也运行所有 agent。Mac 睡眠时 agent 会停住。照[只用一台 Mac](#只用一台-mac) 装好，再接着做[第 5 步](#5-开始第一件事)。
- **加一台常开的 Linux 机器。** 要用几台机器，或者想让 agent 在 Mac 睡眠时也继续工作，选这种；能继续的只有 Linux 上的 agent。Linux 保存数据、提供网页，也运行项目的 manager。你在 Mac 上打开网页，把第一件事交给 Mac 上的 agent。从[第 1 步](#1-准备两台机器)开始。

## 只用一台 Mac

1. 准备一台配备 Apple 芯片的 Mac。安装 Git（代码页需要 2.45 或更高版本），安装并登录 Claude Code 或 Codex。如果用过旧版，先停掉旧服务，把旧数据目录移到别处备份。
2. 打开 [GitHub Releases](https://github.com/path-pass/workriver/releases)，把发布说明里的整条安装命令粘贴到终端。最后会显示 `Installed. Start it with:`，下面是两条启动命令和一条设密码的命令。数据不想放在 `~/workriver-data`，就在命令末尾加 `--data /绝对路径`。
3. 开两个终端窗口，各运行一条启动命令，都保持打开。第一条打印 `serving on 127.0.0.1:47820`，第二条什么都不打印。Mac 重启后，两条都要再运行一次。使用默认目录时，命令如下。

   ```sh
   ~/workriver/bin/workriver serve --data ~/workriver-data
   ```

   ```sh
   ~/workriver/bin/workriver machine --data ~/workriver-data
   ```

4. 再开一个窗口，运行打印的设密码命令，输入两遍网页密码，至少 15 个字符。打开 <http://127.0.0.1:47820/>，输入 Mac 的用户名和这个密码，点「登录」。你会看到「添加第一个项目」。
5. 如果 `command -v workriver` 找到的是旧版程序，在添加项目之前，把它换成指向 `~/workriver/bin/workriver` 的链接，否则 agent 可能调用旧版。

**升级**时，先等 agent 空闲，重启会中断当前这轮工作，进度会丢失。运行新版发布说明里的安装命令；安装时用过 `--data` 的，要带上同一个。然后在两个窗口按 Ctrl+C，再运行两条启动命令。在这之前，运行的仍是旧版本。

**升级会改变数据格式时**，安装脚本会先说明并询问，你回答之前什么都不改。改了以后，旧版本就打不开这份数据了。想留退路，就回答 `n`，用它打印的命令做一份副本，再运行一次安装命令。同意改变，就完整输入 `yes`。退回旧版会丢掉做副本之后的所有记录，而且只在没有别的机器加入时能做：自己启动一个 agent，让它用 [workriver-recover](../skills/workriver-recover/SKILL.md) 这个 skill。

**没有被问到数据格式，就退回旧版时**，首次启动用的是新版的那些 agent，旧版可能启动不了：它们的输出文件用了更新的格式。已经传到网页的输出仍然能看；最后几行如果还没传上去，就看不到，harness 的原始帧也看不了。什么都没有丢：换回新版，这些都能再看到，agent 也能再启动。安装脚本不会提醒这一点。

**停止**时，先在运行 `workriver machine` 的窗口按 Ctrl+C，再在另一个窗口按。agent 不会跟着停，还可能提交代码；两个服务再启动后，它们接着原来的对话。要让 agent 也停下，等两个服务都停了，运行以下命令。这台 Mac 上你的账号运行的所有 workriver，它们的 agent 都会结束。

```sh
pkill -f 'workriver host --lock-fd'
```

**`serve` 打印 `cannot be listened on`**，说明 47820 端口被别的程序占用。把数据目录里 `workriver.json` 的 `page_port` 改成一个空闲端口，重新启动 `serve`，网址也用这个端口。

## 1. 准备两台机器

- 准备一台配备 Apple 芯片的 **Mac** 和一台 x86_64 或 ARM64 的 **Linux** 机器。Linux 需要 glibc 2.28 或更高版本、systemd 用户服务、curl、tar 和 SSH 服务。
- 两台机器都安装 Git，用 `git --version` 核对版本。代码页需要 Git 2.45 或更高版本。通过 SSH 在 Linux 上执行命令时也要能找到 `git-receive-pack`。
- 在两台机器上，用运行 workriver 的账号安装并登录 Claude Code 或 Codex。准备一个 Git 仓库，在远程地址上或 Mac 的文件夹里都可以。

下文的 `always-on` 都换成你从 Mac 登录 Linux 时用的 `用户@主机` 或 SSH 别名。先登录一次，核对主机密钥。回到 Mac 运行以下命令，应当既不询问密码，也不输出任何内容。

```sh
ssh -S none -o BatchMode=yes -o StrictHostKeyChecking=yes always-on true
```

## 2. 在 Linux 安装

用普通账号直接登录 Linux。如果用过旧版，先停掉旧服务，把旧数据目录移到别处备份。

打开 [GitHub Releases](https://github.com/path-pass/workriver/releases)，把发布说明里的整条安装命令粘贴到 Linux 终端。它把安装包解压到 `~/workriver`，再运行包里的 `install.sh`。

看到 `workriver-data: running` 和 `workriver-machine: running`，说明数据服务和机器服务都已启动。按提示输入两遍网页密码，至少 15 个字符。账号名就是脚本显示的 Linux 用户名。若脚本打印了 `sudo loginctl enable-linger` 命令，按原样运行一次，让服务随系统启动。

## 3. 在 Mac 登录网页

在 Mac 终端运行以下命令，把 Linux 上的网页转发到 Mac。保持这个窗口打开。

```sh
ssh -N -L 127.0.0.1:47821:127.0.0.1:47820 always-on
```

打开 <http://127.0.0.1:47821/>，输入账号名和刚设的网页密码，点「登录」。你会看到「添加第一个项目」。

## 4. 让 Mac 加入

1. 点左下角「机器」→「＋ 机器」。给 Mac 起个名字。在「你在那边用 ssh 连常开机器时的名字」里填第 1 步用的 `用户@主机` 或 SSH 别名，点「添加」。只添加你信任的机器，那边的账号能访问全部 workriver 数据。
2. 点「复制加入命令」，在 Mac 的另一个终端粘贴运行。它通过 SSH 从 Linux 取回同一版安装包，装好后打印启动命令。
3. 运行打印的命令。使用默认目录时，命令如下。

   ```sh
   ~/workriver/bin/workriver machine --data ~/workriver-data
   ```

   终端打印 `connected to` 和 SSH 名称，Mac 卡片显示「已连接」。保持终端打开，按 Ctrl+C 可停止 Mac 的机器服务。

## 5. 开始第一件事

1. 在「机器」里依次展开每张卡片，标有「本机」的是保存数据的那台。分别点「添加 Harness」，勾选已登录的程序，核对路径和版本后点「确认」。
2. 点「项目」旁的「＋」，填标题。Manager 选「本机」上的程序，Teamlead 选 Mac 上的程序。点「添加」，项目页打开，manager 随即启动。
3. **派任务前先加仓库。** 点左栏项目名旁的「…」→「项目设置」，在「仓库」下点「添加」。填名称，例如 `notes`，再选来源。

   - 仓库有 remote（例如在 GitHub 上），选「远程地址」，填它的地址。agent 在 workriver 的数据目录里另外克隆一份来工作，不碰你的文件夹；能访问这个地址的已加入机器都能做。运行 agent 的机器（这里是 Mac）要能用 Git 从这个地址拉取和推送。
   - 没有 remote，才选「某台机器上的文件夹」。选 Mac，填仓库的绝对路径。只有这台机器能做，agent 的分支直接建在你的仓库里。

   点「添加」，确认仓库已列出，关闭设置。
4. 在「待办」点「＋ 待办」，写下第一件事，例如「给 README 补一个使用示例」。点「添加」，再点这一行的「开始」，打开草稿。
5. 点「委派」，选 Mac，点「委派」。teamlead 在 Mac 上启动。想让这件事在 Mac 合盖后也继续，就改选 Linux 那台，仓库要用「远程地址」添加。当 agent 需要你批准操作、回答问题或动手时，打开右侧「需要你」，点对应的条目处理。

**把一直要守的写下来。** 点项目名旁的「…」→「项目规矩」。规矩分三份，各占一个标签页，各自保存。保存后 agent 会自己读到，换了 manager、或者你没跟它说就直接委派，也一样。规矩是交给 agent 照着做事的，agent 不照做，也没有什么会拦住它；workriver 真正强制的，是[agent 能做什么](security.zh-CN.md#agent-能做什么)那张表里的内容。

- **全员规矩**：manager、teamlead 和 worker 都会读到，盲审 worker 除外。适合写人人要守的事：什么不能进公开仓库、怎么编译、测试能碰什么。
- **带队规矩**：manager 和 teamlead 会读到。适合写怎么开分支、怎么审查和合并、什么时候要问你。
- **manager 的工作方式**：只有 manager 会读到。适合写先做什么、哪些它可以自己定、怎么汇报。

改动后，workriver 会通知读这一份的 manager 和正在工作的 teamlead，由 teamlead 把和任务有关的告诉 worker。不要在里面写密码或 token：写进去的内容可能传到任何 worker。manager 可以建议修改，它会在项目频道发一条消息。你打开它、在改动下面点「接受」之后，才会生效。

## 6. 升级、停止和排查

只用一台 Mac 时，升级和停止见[只用一台 Mac](#只用一台-mac)，下面重设密码的命令在 Mac 上运行，`--data` 换成启动 `serve` 时用的目录。

**等 agent 空闲后再升级**，重启会中断当前这轮工作，进度会丢失。

1. 先在 Linux 运行新版发布说明里的安装命令，它问 agent 能不能重新启动时，输入 `y`。如果它说数据格式会改变，要完整输入 `yes`；只要有机器加入过，就没有办法再退回旧版本。
2. 刷新网页，在 Mac 卡片上点「复制升级命令」。在 Mac 按 Ctrl+C 停下机器服务，粘贴运行升级命令，再运行它打印的启动命令。若发布说明提到协议有变，当天升级所有机器。

**停止服务**时，先停 Mac 的机器服务，再在 Linux 运行 `systemctl --user stop workriver-machine workriver-data`。要恢复，先在 Linux 运行 `systemctl --user start workriver-data workriver-machine`，再启动 Mac 的机器服务。

两台机器的**数据**默认都在各自的 `~/workriver-data` 下，包括配置文件 `workriver.json` 和每个 agent 的日志 `agents/<id>/sidecar.log`。Mac 的**服务日志**看启动终端。Linux 上用这条命令看两个服务最近的日志。

```sh
journalctl --user -u workriver-data -u workriver-machine -n 50
```

- **网页打不开**，检查转发窗口是否还开着。若 Mac 的 47821 已占用，把转发命令和网址里的 47821 换成同一个空闲端口。
- **没设或忘了密码**，在 Linux 运行 `~/workriver/bin/workriver account password "$(id -un)" --data ~/workriver-data`。重设后所有浏览器都要重新登录。
- **Mac 还没连上**，看 Mac 终端的报错。若 SSH 要求输入密码或打印欢迎语，先让第 1 步的检查通过且没有输出，再重试。
- **找不到程序**，在「添加 Harness」里填可执行文件的绝对路径，点「检查路径」，核对版本后点「确认」。

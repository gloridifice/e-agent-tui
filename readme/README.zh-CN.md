<div align="center">

<img src="logo.png" alt="e 标志" width="128">

# e

</div>

<div align="center">

[English](../README.md) | 简体中文 | [日本語](README.ja-JP.md) | [Français](README.fr-FR.md)

</div>

`e` 是面向 Pi、Codex、Antigravity 和 [DeepSeek Harness (DSH)](https://github.com/deepseek-ai/deepseek-harness) 的终端界面，通过各智能体的原生命令行运行。

> 项目仍处于早期开发阶段，主要支持 Windows 和 PowerShell 环境；同时提供 Linux x64 预编译程序。

https://github.com/user-attachments/assets/45a75c55-7e3b-4af3-b1e2-1c6306b80358

## 快速开始

### 安装

从 [crates.io](https://crates.io/crates/e-agent) 一次安装 `e` 和配套的 `e-server`：

```bash
cargo install e-agent --locked
```

也可以从 [GitHub Releases](https://github.com/gloridifice/e-agent-tui/releases) 下载 Windows x64 ZIP 或 Linux x64 tarball。用 `SHA256SUMS` 校验后，将两个可执行文件解压到 `PATH` 中的同一目录。

安装要使用的运行时，通过它自己的命令行登录：

- **Pi（默认）：** 运行 `npm install --global @earendil-works/pi-coding-agent`，然后在项目目录中运行 `e`。
- **Codex 或 Antigravity：** 将 `codex` 或 `agy` 加入 `PATH`，然后运行 `e --agent codex` 或 `e --agent antigravity`。
- **DSH：** 安装 [Git](https://git-scm.com/)，运行 `npm install --global pnpm @deepseek-ai/dsh`。先运行 `e dsh setup`，再运行 `e --agent dsh`。当前桥接模式下，每个会话只能尝试提交一次提示词，详见 [DSH 指南](../doco/guides/dsh-integration.md)。

运行 `e --help` 查看启动选项，在应用中用 `/help` 查看键盘操作。

### 更新

更新前退出 `e`，并停止仍在运行的 `e-server`。重新运行 `cargo install e-agent --locked`，或用同一发行版里的两个可执行文件一起替换。如果 Cargo 将 `e-server` 列为单独安装的包，请先卸载该包。使用 DSH 时，更新 `e` 或 DSH 后应重新运行 `e dsh setup` 并重启 DSH。

## 功能

- 流式 Markdown 渲染，支持代码语法高亮、表格、Mermaid 图表和 diff 预览。
- 可调整宽度的 Preview 面板和 Reading 模式，便于查看消息与工具输出。
- 多行编辑、输入历史、命令与路径补全，以及提示词队列。
- 选择智能体、模型和推理强度；使用 Pi 时可复用提示词宏。
- 保存会话，在并排面板中分叉或克隆历史。
- Pi 和 Codex 支持后台委派，可查看任务历史和结果。
- 本地 shell 命令以当前用户权限非交互运行，不会进入模型上下文或智能体历史。
- 自定义主题、可配置的快捷键，以及英文或简体中文界面。

## 配置

通过 `/settings` 调整常用设置，或用 `/econfig` 查找配置目录：

- Windows：`%APPDATA%\e`
- Linux：`$XDG_CONFIG_HOME/e`（默认 `~/.config/e`）
- macOS：`~/.config/e`

设置保存在 `config.toml` 中；设置 `language = "zh-CN"` 可启用简体中文。默认语言和回退语言均为英文。凭据和原生会话文件由各智能体自行管理。

参照[快捷键指南](../doco/guides/key-mapping.md)和[默认绑定](../crates/e-tui/assets/default_key_mapping.toml)自定义 `key_mapping.toml`。自定义主题的 TOML 文件放在 `themes/` 下，可参考[内置主题](../crates/e-tui/assets/themes/)。`/reload` 会重新加载本地设置和主题。

## 从源码构建

需要 Git 和 Rust/Cargo，运行时仍需满足上文的依赖要求。

```bash
git clone https://github.com/gloridifice/e-agent-tui.git e
cd e
cargo build --release --locked -p e-agent --bins
```

两个可执行文件都在 `target/release/` 中（Windows 上带 `.exe` 后缀）。从本地仓库安装、修改桥接插件和构建性能分析版本的方法见[开发指南](../doco/guides/development.md)。

## 许可证

可选择按 [MIT](../LICENSE-MIT) 或 [Apache-2.0](../LICENSE-APACHE) 许可证使用。

## 开发

欢迎提交 Issue。项目仍处于原型阶段，暂不接受 Pull Request。

- [文档索引](../doco/README.md)
- [开发指南](../doco/guides/development.md)
- [架构](../doco/architecture.md)
- [测试与验证](../doco/guides/testing.md)
- [问题排查](../doco/guides/troubleshooting.md)

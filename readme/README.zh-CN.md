<div align="center">

<img src="logo.png" alt="e 标志" width="128">

# e

</div>

<div align="center">

[English](../README.md) | 简体中文 | [日本語](README.ja-JP.md) | [Français](README.fr-FR.md)

</div>

`e` 是面向 Pi 和 [DeepSeek Harness (DSH)](https://github.com/deepseek-ai/deepseek-harness) 等编程智能体的终端界面，使用各智能体的原生运行时。

> 项目仍处于早期开发阶段，主要支持 Windows 和 PowerShell 环境；同时提供 Linux x64 预编译程序。

https://github.com/user-attachments/assets/45a75c55-7e3b-4af3-b1e2-1c6306b80358

## 快速开始

### 安装

安装要使用的智能体运行时：

- **Pi（默认）：** `npm install --global @earendil-works/pi-coding-agent`
- **DeepSeek Harness：** 安装 [Git](https://git-scm.com/)，再运行 `npm install --global pnpm @deepseek-ai/dsh`。

从 [GitHub Releases](https://github.com/gloridifice/e/releases) 下载 `e` 的 Windows x64 ZIP 或 Linux x64 tarball，用 `SHA256SUMS` 校验后，将 `e.exe` 或 `e` 解压到 `PATH` 中的目录。也可以用 Rust 和 Cargo 在仓库根目录运行 `cargo install --path crates/e-agent --locked`，从源码安装。

在项目目录中运行 `e` 即可使用 Pi。使用 DSH 时，先运行 `e dsh setup`，再在项目目录中运行 `e --agent dsh`。

运行 `e --help` 查看启动选项，在应用中用 `/help` 查看键盘操作。另见 [DSH 配置与升级](../doco/guides/dsh-integration.md)和[运行时要求](../doco/guides/development.md#prerequisites)。

### 更新

用新版可执行文件替换已安装的文件，或更新本地仓库后重新运行 Cargo 安装命令。如果使用 DSH，更新 DSH 或 `e` 后，重新运行 `e dsh setup`，再重启正在运行的 DSH 服务以加载新版桥接插件。

## 功能

- 流式 Markdown 渲染，支持代码语法高亮、表格、Mermaid 图表和 diff 预览。
- 可调整宽度的 Preview 面板和 Reading 模式，便于查看消息与工具输出。
- 多行编辑、输入历史、命令与路径补全，以及提示词队列。
- 模型与推理强度选择、可复用的提示词宏，以及可配置的上下文压缩模型。
- Pi 原生认证、MCP 管理，以及会话恢复、分叉和克隆。
- 本地 shell 命令不会进入模型上下文或智能体历史；命令以非交互方式运行，使用当前用户的权限。
- 执行历史展示操作耗时和 token／费用时间线。导出的元数据可能包含敏感的命令参数。
- 自定义主题、可配置的快捷键，以及英文或简体中文界面。

## 配置

通过 `/settings` 调整常用设置，或用 `/econfig` 查找配置目录：

- Windows：`%APPDATA%\e`
- Linux：`$XDG_CONFIG_HOME/e`（默认 `~/.config/e`）
- macOS：`~/.config/e`

设置保存在 `config.toml` 中；设置 `language = "zh-CN"` 可启用简体中文。默认语言和回退语言均为英文。智能体凭据和会话文件仍由 DSH 或 Pi 管理。

参照[快捷键指南](../doco/guides/key-mapping.md)和[默认绑定](../crates/e-tui/assets/default_key_mapping.toml)自定义 `key_mapping.toml`。自定义主题的 TOML 文件放在 `themes/` 下，可参考[内置主题](../crates/e-tui/assets/themes/)。`/reload` 会重新加载配置、主题和后端资源。

## 从源码构建

需要 Git 和 Rust/Cargo，运行时仍需满足上文的依赖要求。

```bash
git clone https://github.com/gloridifice/e.git
cd e
cargo build --release --locked -p e-agent --bin e
```

可执行文件是 `target/release/e`（Windows 为 `target/release/e.exe`）。从本地仓库安装、修改桥接插件和构建性能分析版本的方法见[开发指南](../doco/guides/development.md)。

## 许可证

可选择按 [MIT](../LICENSE-MIT) 或 [Apache-2.0](../LICENSE-APACHE) 许可证使用。

## 开发

欢迎提交 Issue。项目仍处于原型阶段，暂不接受 Pull Request。

- [文档索引](../doco/README.md)
- [开发指南](../doco/guides/development.md)
- [架构](../doco/architecture.md)
- [测试与验证](../doco/guides/testing.md)
- [问题排查](../doco/guides/troubleshooting.md)

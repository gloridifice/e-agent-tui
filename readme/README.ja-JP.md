<div align="center">

<img src="logo.png" alt="e のロゴ" width="128">

# e

</div>

<div align="center">

[English](../README.md) | [简体中文](README.zh-CN.md) | 日本語 | [Français](README.fr-FR.md)

</div>

`e` は Pi、Codex、Antigravity、[DeepSeek Harness (DSH)](https://github.com/deepseek-ai/deepseek-harness) 向けのターミナル UI です。各エージェントをそれぞれの CLI で実行します。

> 開発初期のソフトウェアです。主なサポート環境は Windows と PowerShell で、Linux x64 向けのビルド済みバイナリも提供しています。

https://github.com/user-attachments/assets/45a75c55-7e3b-4af3-b1e2-1c6306b80358

## クイックスタート

### インストール

[crates.io](https://crates.io/crates/e-agent) から `e` と `e-server` をまとめてインストールできます。

```bash
cargo install e-agent --locked
```

ビルド済みバイナリを使う場合は、[GitHub Releases](https://github.com/gloridifice/e-agent-tui/releases) から Windows x64 向け ZIP または Linux x64 向け tarball をダウンロードします。`SHA256SUMS` で検証し、両方の実行ファイルを `PATH` が通った同じディレクトリに展開します。

使うエージェントのランタイムをインストールし、その CLI でサインインします。

- **Pi（既定）：** `npm install --global @earendil-works/pi-coding-agent` を実行し、プロジェクトのディレクトリで `e` を起動します。
- **Codex または Antigravity：** `codex` または `agy` を `PATH` に追加し、`e --agent codex` または `e --agent antigravity` を実行します。
- **DSH：** [Git](https://git-scm.com/) をインストールし、`npm install --global pnpm @deepseek-ai/dsh` を実行します。`e --agent dsh` の前に `e dsh setup` を実行します。現在のブリッジでは、1 セッションにつきプロンプトを 1 回だけ送信できます。詳しくは [DSH ガイド](../doco/guides/dsh-integration.md)を参照してください。

起動オプションは `e --help`、アプリ内のキー操作は `/help` で確認できます。

### 更新

更新前に `e` を終了し、実行中の `e-server` を停止します。`cargo install e-agent --locked` を再実行するか、同じリリースの実行ファイルで 2 つとも置き換えます。Cargo で `e-server` が個別のインストール済みパッケージとして表示される場合は、先にアンインストールします。DSH を使う場合は、`e` または DSH の更新後に `e dsh setup` を再実行し、DSH を再起動します。

## 機能

- コードのシンタックスハイライト、表、Mermaid 図、diff プレビューに対応した Markdown のストリーミング表示。
- メッセージやツール出力を確認できる、幅を調整可能な Preview ペインと Reading モード。
- 複数行編集、入力履歴、コマンドとパスの補完、プロンプトのキュー。
- エージェント、モデル、推論強度の選択と、Pi で使える再利用可能なプロンプトマクロ。
- 会話の保存と、並べたペインでの履歴の分岐・複製。
- Pi と Codex からのバックグラウンド委任。タスクの履歴と結果を確認できます。
- ユーザー自身の権限で非対話形式で実行するローカル shell コマンド。モデルのコンテキストやエージェントの履歴には残りません。
- カスタムテーマ、変更可能なキーバインド、英語または簡体字中国語の UI。

## 設定

一般的な設定は `/settings` で変更できます。設定ディレクトリは `/econfig` で確認できます。

- Windows：`%APPDATA%\e`
- Linux：`$XDG_CONFIG_HOME/e`（既定値は `~/.config/e`）
- macOS：`~/.config/e`

設定は `config.toml` に保存されます。簡体字中国語を使うには `language = "zh-CN"` を指定してください。既定の言語とフォールバック言語は英語です。認証情報とネイティブのセッションファイルは各エージェントが管理します。

`key_mapping.toml` の変更には[キーマッピングガイド](../doco/guides/key-mapping.md)と[既定のキーバインド](../crates/e-tui/assets/default_key_mapping.toml)を参照してください。カスタムテーマの TOML ファイルは `themes/` に配置します。[同梱テーマ](../crates/e-tui/assets/themes/)を参考にできます。`/reload` はローカル設定とテーマを再読み込みします。

## ソースからビルド

Git と Rust/Cargo が必要です。実行時には上記のランタイム要件も満たしてください。

```bash
git clone https://github.com/gloridifice/e-agent-tui.git e
cd e
cargo build --release --locked -p e-agent --bins
```

実行ファイルは両方とも `target/release/` に生成されます（Windows では `.exe` が付きます）。チェックアウトしたソースからのインストール、ブリッジの変更、プロファイリング用ビルドについては[開発ガイド](../doco/guides/development.md)を参照してください。

## ライセンス

[MIT](../LICENSE-MIT) または [Apache-2.0](../LICENSE-APACHE) のいずれかを選択できます。

## 開発

Issue は歓迎します。プロトタイプ段階のため、Pull Request はまだ受け付けていません。

- [ドキュメント一覧](../doco/README.md)
- [開発ガイド](../doco/guides/development.md)
- [アーキテクチャ](../doco/architecture.md)
- [テストと検証](../doco/guides/testing.md)
- [トラブルシューティング](../doco/guides/troubleshooting.md)

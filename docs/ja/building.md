[简体中文](../building.md) · [English](../en/building.md) · [日本語](building.md)

# ソースからのビルド

開発者向けに、NanaType をソースからビルド・テスト・パッケージ化する手順をまとめています。初めての方は [使い方ガイド](usage.md) を、配布版の更新は [アップデートの確認](updates.md) を先にご覧ください。

**このページの案内**：環境とビルド → テストとスナップショット → パッケージング → 開発用スイッチ → プロジェクト構成

ビルド、テスト、パッケージングと開発用の補助オプションです。機能の概要は [README](../../README.ja.md) をご覧ください。

## 環境

Rust 1.98 以上と Windows 10 SDK（アイコンとバージョンリソース用）が必要です。NanaUI と nanalive-spout（Spout2 送信側）は固定 rev の GitHub リモートリポジトリとして参照され、初回ビルド時に cargo が自動で取得するため、ローカルにチェックアウトする必要はありません。nanalive-spout のビルドには git が必要です（Spout2 のサブモジュールを取得します）。

WebM のデコードには固定バージョンの libvpx を使います。Windows と Apple Silicon では初回ビルド時に上流のビルド済み静的ライブラリをダウンロードして検証するので、実行時に追加のインストールは不要です。Intel Mac ではソースからビルドするため、`brew install nasm` と `rustup component add llvm-tools` が必要です。ソースビルドが必要なその他のプラットフォームでは `shiguredo_libvpx/source-build` フィーチャーを有効にできます。

```bash
cargo run -p nanatype
```

開発ビルドでは、ワークスペースのコードは完全なデバッグ情報を保持し、サードパーティ依存は行番号のみを保持して、コンパイルとリンク時のデバッグデータを減らしています。アプリの機能には影響しませんが、サードパーティ依存をデバッグするときは変数や型の情報がありません。

リリースは既定で `dist` を使います：`opt-level = "s"`、thin LTO、単一 codegen unit、PDB は別途生成。`dist-small` は `z` を使い、機能は同じです。[性能比較](../release-profile-performance.md)ではポータブル版がさらに約 2 MiB 小さくなる一方、主要シナリオの CPU 時間が約 16%〜27% 増えるため、オプション扱いのままです。

[S/Z 混合実験](../release-profile-performance.md)ではさらに約 178 KiB（0.49%）しか縮まらず、一部の P95 が悪化したため、既定は純粋な `s` のままです。

日常のチェックには、リンクを避けられる `cargo check -p nanatype` と、コンパイル時間を確認できる `cargo build -p nanatype --timings` が使えます。

```bash
cargo test --workspace --exclude nanatype
```

すべてのウィンドウの UI スナップショットをオフスクリーンで描画します（デスクトップにウィンドウは開きません）。

```bash
cargo run -p nanatype --example snapshots -- target/snapshots nanatype.night ja-JP
```

パッケージング（`nana-packager` と Inno Setup 6 が必要）：

```bash
pwsh scripts/package.ps1
```

より小さいポータブル版は `pwsh scripts/package.ps1 -Portable -Profile dist-small` で作れます。パッケージングスクリプトはリリースビルドのインクリメンタルコンパイルを常に無効にし、ロックファイルを使います。コンパイル、ライセンス、リリースの自己チェックのいずれかに失敗すると停止します。ポータブル版には自己チェックで生成された `data/` のユーザーデータは含まれず、初回起動時にアプリが作成します。内蔵フォント、デコーダー、GPU フォールバック描画、クラッシュからの復旧はすべて含まれます。

macOS では `NanaType.app`、zip、dmg を作ります（`nana-packager` が必要、成果物は未署名）。

```bash
scripts/package-macos.sh
```

Syphon は nanalive-spout リポジトリの `nanalive-syphon` をプログラムに静的リンクしているため、`Syphon.framework` を同梱する必要はありません。初回ビルドには Xcode Command Line Tools が必要です。ライセンス全文（Syphon Metal サーバーの表記を含む）は `Contents/Resources/THIRD_PARTY_LICENSES.txt` にあり、`scripts/third-party-notices.py --bundle` が macOS ターゲットの依存から生成します。

`vX.Y.Z` タグを push すると、`.github/workflows/release.yml` が Windows と macOS でこの 2 つのスクリプトを実行し、署名付きの更新マニフェストを生成してドラフト Release を作成します。[アップデートの確認](updates.md) を参照してください。

開発用の環境変数（デバッグビルドか、明示的に設定したときのみ有効）：

| 変数 | 効果 |
| --- | --- |
| `NANATYPE_DEBUG=1` | セッションログを Trace レベルで記録し、すべてディスクに書き出します（「詳細ログ」に Trace を加えたもの）。[ログ](logging.md) を参照 |
| `NANATYPE_DEMO=1` | 起動 1.5 秒後にサンプルのセリフを再生（デバッグビルド） |
| `NANATYPE_DEMO_MARKUP=<マークアップ>` | 自動再生するサンプルのセリフを上書き（`NANATYPE_DEMO` が必要） |
| `NANATYPE_EXIT_AFTER=<ミリ秒>` | 時間になったら正常終了（起動時間の計測、ログのフラッシュ用） |
| `NANATYPE_OPAQUE=1` | オーバーレイウィンドウを不透明にする（デバッグビルド） |
| `NANATYPE_PERF=<JSON ファイル>` | 終了時に各ネイティブウィンドウの表示／出力フレーム数、ホストのコールバック時間、利用可能な作業数を保存。最初の 2 秒は破棄 |

描画の流れ、フレームスケジューリング、サーフェスの分岐は [描画パイプライン](../rendering-pipeline.md)、描画の計測、GPU タイムスタンプ、スクリーンショット比較と制限は [描画最適化の詳細](../rendering-performance.md) を参照してください（いずれも中国語）。

## プロジェクト構成

| crate | 内容 |
| --- | --- |
| `crates/model` | セリフのドキュメントモデル：文字区間、ルビ、スタンプ、マーカー |
| `crates/markup` | マークアップ言語の解析とシリアライズ、テンプレート |
| `crates/playback` | 表示タイムライン、プレイヤーの状態機械、ミラーの差分、キュー |
| `crates/pkg` | パッケージマニフェスト、整合性チェック、`.ntpkg` アーカイブ |
| `crates/wgsl` | WGSL シェーダー・マテリアルのサンドボックス検証とコスト解析 |
| `crates/template` | 宣言的テンプレート IR、Skin Kit トークン、Vue SFC コンパイラ |
| `crates/skin` | スキンパッケージ：マニフェスト、ローワリング、内蔵スキン／フォント、インストールとエクスポート |
| `crates/settings` | 設定の構造、スキーマ判定、アトミックな書き込み、ウィンドウ位置 |
| `crates/audio` | デコード、ミキシング、サンプル単位のスケジューリング |
| `crates/net` | 共通 HTTP クライアント（`ureq`）とポーリング型 WebSocket ランナー |
| `crates/platform` | プラットフォーム連携（Windows／macOS）と OS 資格情報ストレージ |
| `crates/bridge` | VTube Studio、OSC、WebSocket |
| `crates/chat` | 統合ライブチャット：blivechat・LAPLACE Event Bridge・彗星号・Twitch IRC の匿名受信、デバイスコードログインと Helix 送信、画像キャッシュ |
| `crates/lyrics` | 歌詞の解析・同期と外部歌詞ソース |
| `crates/stickers` | スタンプパック、フレームキャッシュと Telegram インポート |
| `crates/speech` | 音声認識とテキストマッチ |
| `crates/tts` | 音声合成とナレーション |
| `crates/plugins` | インプロセス QuickJS-NG Wasmtime プラグインランタイム |
| `crates/diag` | 構造化診断とログの秘匿化 |
| `crates/core` | セッションロジック：下書き、送信、続行、キュー、履歴、巻き戻し |
| `crates/update` | アップデートの確認：署名付き Release マニフェスト、ファイルプロキシ、検証付きダウンロード |
| `app` | NanaType：NanaUI ホスト、ウィンドウ、ビュー、描画、i18n、ホットキー、トレイ、Spout |

純粋なロジックの crate は UI フレームワークに依存せず、単独でテストできます。

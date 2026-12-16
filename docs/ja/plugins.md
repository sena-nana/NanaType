[简体中文](../plugins.md) · [English](../en/plugins.md) · [日本語](plugins.md)

# 統合パッケージと Vue SFC スクリプトプラグイン

> **対象**：Vue 3 SFC テンプレート（`.vue`）、Skin Kit v1、およびプロセス内 QuickJS-NG Wasm スクリプトの仕様・制限・セキュリティモデルを説明します。

パッケージは `package.toml` で識別・権限を宣言し、`skin.toml`（Schema 6 DesignSystem + Skin Kit v1）で外観、`templates/*.vue` でテンプレートやスクリプトを提供します。`capabilities` には `skin`・`template`・`script`・`resources`・`sounds`（[サウンドパック](skins.md#サウンドパック)）を指定できます。

- 現在の形式は `format = 1`、`schema = 6` です（`schema != 6` は拒否されます）。
- テンプレートはホスト提供の 12 種の **Skin Kit v1** コンポーネント（`NanaFrame`〜`NanaCanvas`）を組み合わせ、事前検査で `template.used_components ⊆ skin.provided_components` を厳密検証します（Schema 6 では `[skin.kit].import` と `[components.*]` の両方で `nana_dialogue` と `nana_log` が拒否されます。会話枠・履歴は `[dialogue]`・`[history]`・`[design_system]` で構成してください）。

## Vue SFC とスクリプト API

- `defineMeta` / `defineParams` / `definePresets` / `defineParamGroups` の静的マクロのみを使う `.vue` は `capabilities = ["template"]` となり、Wasm を起動せずゼロスクリプトで描画します。
- `reactive` / `computed` / `onEvent` / `onTick` / `defineCommand` / `useData` / `drawCanvas` / `exportBinding` を使う場合は `capabilities = ["template", "script"]` と `[script]`（`reads`、`memory_mb = 2..=16`）を宣言します。`useData(id, query?)` は単一の読み取り専用ホスト import `nanatype::host_data_query` を通じて `[script].reads` に宣言された `text` / `json` / `nthz` データを値渡しで同期照会します（1 ディスパッチ最大 8 回・1 結果 64 KiB・合計 120 KiB 予算）。
- 開発時は `<script setup lang="ts">` と `@nanatype/vue`（`packages/nanatype-vue/nanatype-vue.d.ts`）を利用でき、書き出し時に `ts-export` 機能（`oxc`）で純 JS へ変換されます（実行時は未変換の `lang="ts"` を拒否します）。
- 描画は `<NanaCanvas>` 用のコンパクトなバイナリ命令バッファ（`clear` / `rect` / `roundRect` / `circle` / `line` / `polyline` / `text`、最大 2048 命令）で 1 回の `memory.read` でホストへ渡され、状態更新は `state.<key>` ごとの細粒度シグナルへ差分反映されます（リストは構造比較で変化を検出し、他パッケージのテンプレートからは `plugin.<pkg>.<key>` で読み取り専用参照できます。ドット区切り ID 例 `plugin.example.counter.count` や `v-for="item in plugin.<pkg>.<list>"` にも対応）。

## セキュリティ・ハイブリッドライフサイクル・プロセス内サンドボックス

- **2 層ハイブリッド有効化・同意と TOCTOU 検証**：`skin`・`template`・`resources`・`sounds` などの非スクリプト機能はインストール直後から有効になり、`settings.disabled_packages`（「パッケージリソース有効」）で個別にオン／オフできます。一方 `["script"]` 機能は `settings.enabled_plugins` と `settings.plugin_approvals`（「スクリプトの同意／実行状態」）で独立して制御され、リソースを有効化し直してもスクリプト同意が暗黙に付与されることはありません。`["script"]` の有効化前にはユーザーの確認と同意が必要で、確定時にバックグラウンドで軽量な BLAKE3 ダイジェスト再検証（SFC 再コンパイルなし）を行い、レビュー中のファイル改変（TOCTOU）や `package.integrity.json`（Ed25519 署名）の不整合があれば有効化を拒否します。
- **最小権限 `quickjs-ng.wasm`**：WASI OS スタブをすべて無権限に保ち、読み取り専用の `nanatype::host_data_query` import 1 つのみを持つ `crates/plugins/runtime/quickjs-ng.wasm` を Wasmtime AOT（`.cwasm`）で実行します。各プラグインは専用のバックグラウンドスケジューラと 2 ms スリープ Epoch ウォッチドッグ（待機時 CPU 0%）配下で動作し、既定 8 MiB（宣言時 2〜16 MiB）のリニアメモリ上限とパッケージ単位のサーキットブレーカーにより障害時でもホストや他プラグインを保護します（Trap / タイムアウト時は損傷した VM メモリを即座に破棄します）。

サンプルは `docs/examples/counter-plugin/` および `docs/examples/phrase-plugin/` を参照してください（最新ベンチマークは[プラグインの性能・予算・隔離](../plugin-performance.md)）。

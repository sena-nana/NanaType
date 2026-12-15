[简体中文](../plugins.md) · [English](../en/plugins.md) · [日本語](plugins.md)

# 統合パッケージと Vue SFC スクリプトプラグイン

> **対象**：Vue 3 SFC テンプレート（`.vue`）、Skin Kit v1、およびプロセス内 QuickJS-NG Wasm スクリプトの仕様・制限・セキュリティモデルを説明します。

パッケージは `package.toml` で識別・権限を宣言し、`skin.toml`（Schema 4 DesignSystem + Skin Kit v1）で外観、`templates/*.vue` でテンプレートやスクリプトを提供します。`capabilities` には `skin`・`template`・`script`・`resources`・`sounds`（[サウンドパック](skins.md#サウンドパック)）を指定できます。

- 現在の形式は `format = 1`、`schema = 4` です。
- テンプレートはホスト提供の **Skin Kit v1**（13 コンポーネント：`NanaFrame`〜`NanaCanvas`）のみを組み合わせ、事前検査で `template.used_components ⊆ skin.provided_components` を厳密検証します。

## Vue SFC とスクリプト API

- `defineMeta` / `defineParams` / `definePresets` / `defineParamGroups` の静的マクロのみを使う `.vue` は `capabilities = ["template"]` となり、Wasm を起動せずゼロスクリプトで描画します。
- `reactive` / `computed` / `onEvent` / `onTick` / `defineCommand` / `useData` / `drawCanvas` / `exportBinding` を使う場合は `capabilities = ["template", "script"]` と `[script]`（`reads`、`memory_mb = 2..=16`）を宣言します。`useData(id, query?)` は単一の読み取り専用ホスト import `nanatype::host_data_query` を通じて `[script].reads` に宣言された `text` / `json` / `nthz` データを値渡しで同期照会します（1 ディスパッチ最大 8 回・1 結果 64 KiB・合計 120 KiB 予算）。
- 開発時は `<script setup lang="ts">` と `@nanatype/vue`（`packages/nanatype-vue/nanatype-vue.d.ts`）を利用でき、書き出し時に `ts-export` 機能（`oxc`）で純 JS へ変換されます（実行時は未変換の `lang="ts"` を拒否します）。
- 描画は `<NanaCanvas>` 用のコンパクトなバイナリ命令バッファ（`clear` / `rect` / `roundRect` / `circle` / `line` / `polyline` / `text`、最大 2048 命令）で 1 回の `memory.read` でホストへ渡され、状態更新は `state.<key>` ごとの細粒度シグナルへ差分反映されます。

## セキュリティ・プロセス内サンドボックス

- **同意と署名**：`["script"]` を含むパッケージは有効化前にユーザーの確認と同意が必要で、BLAKE3 指紋および任意の `package.integrity.json`（Ed25519 署名）を検証します。
- **最小権限 `quickjs-ng.wasm`**：WASI OS スタブをすべて無権限に保ち、読み取り専用の `nanatype::host_data_query` import 1 つのみを持つ `crates/plugins/runtime/quickjs-ng.wasm` を Wasmtime AOT（`.cwasm`）で実行します。各プラグインは専用のバックグラウンドスケジューラと 2 ms スリープ Epoch ウォッチドッグ（待機時 CPU 0%）配下で動作し、既定 8 MiB（宣言時 2〜16 MiB）のリニアメモリ上限とパッケージ単位のサーキットブレーカーにより障害時でもホストや他プラグインを保護します（Trap / タイムアウト時は損傷した VM メモリを即座に破棄します）。

サンプルは `docs/examples/counter-plugin/` および `docs/examples/phrase-plugin/` を参照してください（最新ベンチマークは[プラグインの性能・予算・隔離](../plugin-performance.md)）。

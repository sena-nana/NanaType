[简体中文](../plugins.md) · [English](../en/plugins.md) · [日本語](plugins.md)

# プラグイン・テンプレート・統合パッケージ制作ガイド

このガイドはスキン作者、テンプレート作者、スクリプトプラグイン作者向けです。現在の NanaType 1.0 における**統合 `.ntpkg` パッケージ、Schema 4 / Skin Kit v1、プロセス内 QuickJS-NG ランタイム**を前提とし、インポート・プレビュー・審査可能なパッケージを作る方法と、越えてはならないホスト境界を説明します。

公開 API の型は [`@nanatype/vue`](../../packages/nanatype-vue/nanatype-vue.d.ts) にあります。AI アシスタントに同じ手順で作成・修正・審査させる場合は、リポジトリ内の[プラグイン制作スキル](../../.agents/skills/nanatype-plugin-authoring/SKILL.md)を参照してください。

## 1. パッケージの種類を決める

1 つのパッケージに 1 つの機能だけを入れても、複数のケイパビリティを組み合わせても構いません。`capabilities` は実際の内容と一致している必要があります。

| `capabilities` | 用途 | 内容 |
| --- | --- | --- |
| `["template"]` | 純粋な宣言型シーンテンプレート | `templates/*.vue`。静的マクロだけなら Wasm は起動しない |
| `["template", "script"]` | 実行時ロジック付きテンプレート | `templates/*.vue`。少なくとも 1 つの実行時 `<script setup>` を含む |
| `["resources"]` | 画像・フォント・データなど | マニフェスト以外のリソースが 1 つ以上。データには `[data.<id>]` も必要 |
| `["skin"]`（テンプレート同梱時は `template` または `script` も追加） | スキンパッケージ。独自テンプレートを同梱可能 | `skin.ntcss`、任意の機能設定 `skin.toml`、素材 |
| `["sounds"]` | サウンドパック | `sounds.toml` と音声ファイル |

現在の形式は `format = 1`、`schema = 4` です。旧 `.ntskin`、旧 TOML テンプレート、Lua の `main.lua` は非対応です。

最小構成:

```text
example.counter/
├── package.toml
└── templates/
    └── counter.vue
```

`templates/` 下のファイル名から拡張子を除いた部分がテンプレート ID です。`counter.vue` は `counter` として登録されます。標準テンプレートを外部から置き換える場合は、対象 ID をそのままファイル名にします（例: `templates/nanatype.now_playing.vue`）。

## 2. クイックスタート：台詞カウンター

次のパッケージはパラメーター、Skin Kit コンポーネント、リアクティブ状態、イベント購読、ローカルコマンド、バイナリ Canvas を使います。追加リソースや `[script]` テーブルは不要です。

```toml
# package.toml
format = 1
schema = 4
id = "example.counter"
version = "1.0.0"
capabilities = ["template", "script"]
name = { ja-JP = "台詞カウンター", en-US = "Line counter" }
description = { ja-JP = "再生した台詞を数える", en-US = "Counts played lines" }
author = "作者名"
license = "MIT"
created_at = "2026-12-16"
licensed_to = "全ユーザー"
```

```vue
<!-- templates/counter.vue -->
<script setup>
defineMeta({
  name: { "ja-JP": "台詞カウンター", "en-US": "Line counter" },
  default_size: [320, 156],
  overscan: 6,
  fit: "scale",
});

defineParams({
  title: {
    type: "text",
    default: "LINE COUNTER",
    order: 1,
    name: { "ja-JP": "タイトル", "en-US": "Title" },
  },
  show_meter: {
    type: "bool",
    default: true,
    order: 2,
    name: { "ja-JP": "メーターを表示", "en-US": "Show meter" },
  },
});

const state = reactive({ count: 0 });

function redraw() {
  const reached = Math.min(state.count, 20);
  drawCanvas("meter", 240, 24, (ctx) => {
    ctx.clear([0, 0, 0, 0]);
    ctx.roundRect(0, 0, 240, 24, 8, [225, 230, 235, 255]);
    if (reached > 0) {
      ctx.roundRect(0, 0, reached * 12, 24, 8, [60, 150, 210, 255]);
    }
  });
}

onEvent("line_start", () => {
  state.count += 1;
  redraw();
});

defineCommand("reset", () => {
  state.count = 0;
  redraw();
}, {
  label: { "ja-JP": "カウントをリセット", "en-US": "Reset counter" },
});

redraw();
</script>

<template>
  <NanaPanel class="counter-panel">
    <Col gap="8" align="stretch">
      <Text role="meta" color="text_muted">{{ param.title }}</Text>
      <Text role="heading" align="center">{{ state.count | int }}</Text>
      <NanaProgress :value="state.count" max="20" thickness="6" />
      <NanaCanvas v-if="param.show_meter" id="meter" width="240" height="24" />
      <NanaBadge variant="accent" @click="reset">リセット</NanaBadge>
    </Col>
  </NanaPanel>
</template>

<style scoped>
.counter-panel {
  width: fill;
  height: fill;
  padding: 14px;
}
</style>
```

インポートと確認:

1. **設定 › プラグインとパッケージ** で「パッケージをインポート」を選び、フォルダーまたは `.ntpkg` を指定します。インポートは検証だけで、スクリプトを実行しません。
2. パッケージのスイッチを入れ、出所、作者、ライセンス、宣言データ、コマンド、バインディング、内容指紋を確認します。信頼できる出所であることを自分で確認し、「同意してこのプラグインを起動」を押します。
3. 有効化後、**プラグインとパッケージ**ページにコマンドボタンとテンプレートプレビューが表示されます。独立したウィンドウとして表示するには、**設定 › 外観と再生 › スキンとコンポーネント › コンポーネントを追加** でテンプレートを選びます。テンプレートパラメーターはそのコンポーネントを選んで「テンプレート」で調整し、「画面に適用」で反映されます。値はコンポーネントごとに保存されます。

完全なインポート例は [`docs/examples/counter-plugin/`](../examples/counter-plugin/) と [`docs/examples/phrase-plugin/`](../examples/phrase-plugin/) にあり、同じ場所の `counter-plugin.ntpkg` / `phrase-plugin.ntpkg` が利用できます。

## 3. パッケージマニフェスト、依存、上限

### `package.toml`

ルートキーは厳密に解析されます。未知のキー、綴り間違い、内容と一致しないケイパビリティはインポートを失敗させます。

| フィールド | 内容 |
| --- | --- |
| `format = 1`、`schema = 4` | 現在の唯一の形式 |
| `id` | 1〜64 バイト。小文字英字または数字で始まり、小文字英字・数字・`.`・`_`・`-` のみ。末尾の `.` と `..` は不可 |
| `version` | 正確な 3 段の数値バージョン（例: `1.0.0`）。依存側も完全一致 |
| `capabilities` | 上記 5 種類の空でない組み合わせ |
| `name`、`description` | 文字列または言語マップ（例: `{ ja-JP = "…", en-US = "…" }`） |
| `author`、`license`、`licensed_to` | 作者、ライセンス、許諾対象 |
| `created_at` | 省略可。有効な `YYYY-MM-DD` |
| `min_app`、`base`、`preview`、`tags`、`catalogue_order`、`derived_from` | 省略可能なメタデータ。`base` はスキン継承、`derived_from` は未署名の派生コピー識別用 |

依存は同じテーブルに書き、宣言済みの閉包に存在しなければなりません。

```toml
[dependencies]
"example.words" = "1.2.0"
"example.shared" = "1.0.4"
```

1 パッケージに宣言できる依存は最大 32 件です。パッケージ内のパスは相対パスです。別パッケージのリソースは `pkg:example.shared/images/paper.png`、内蔵フォントは `builtin:fonts/LXGWWenKai-Regular.ttf` と書きます。ルート外への脱出、未宣言・循環・競合する依存、ワイルドカード版は拒否されます。

### `[script]`

`[script]` はスクリプトパッケージだけが宣言できます。省略可能で、省略時はデータを読めず、メモリ上限は 8 MiB です。

```toml
[script]
reads = ["phrases", "pkg:example.words/common"]
memory_mb = 8
```

- `reads`: 最大 32 件の重複しない参照。ローカルの `[data.<id>]` または直接依存するパッケージのデータを指す。
- `memory_mb`: 2〜16。省略時は 8。

### `[data.<id>]`

形式はファイル拡張子ではなく宣言で決まります。`text`、`json`、`nthz` に対応し、すべて形式バージョンは `1` です。

```toml
[data.phrases]
path = "data/phrases.json"
format = "json"
format_version = 1
source = "このパッケージ用に作成"
license = "MIT"
constraints = {
  type = "object",
  required = ["phrases"],
  max_depth = 4,
  max_items = 100,
  max_string = 256,
}
```

- 各データには空でない `source` と `license` が必要です。1 パッケージ最大 64 件。
- `text`: UTF-8、生データ最大 4 MiB、最大 1,000,000 行。
- `json`: 生データ最大 8 MiB。`constraints` は `type`、`required`、`max_depth`、`max_items`、`max_string`、`number_range` に対応。
- `nthz`: 筆順コンテナー、最大 32 MiB。インポート時に全ブロックと筆順を検証。
- インポート時にローカルと依存先の全データを検証します。スクリプトは宣言した `reads` の値スナップショットだけを読めます。

### パッケージ予算

- 依存閉包全体で最大 4,096 ファイル、合計 256 MiB、単一ファイル最大 64 MiB。
- `package.toml` は最大 64 KiB、各 `.vue` は最大 512 KiB、テンプレートは 1 パッケージ最大 16 個。
- 1 テンプレートは最大 128 ノード、入れ子 16 段、条件 8 段、1 テキストノードの補間は最大 16 個。
- 1 パッケージの実行時スクリプトソース合計は最大 128 KiB。1 メッセージのエンコードは最大 256 KiB。
- シンボリックリンク、大文字小文字の衝突、Windows の予約デバイス名は拒否されます。

## 4. Vue SFC テンプレートを書く

### ファイル構成とスクリプトモード

1 つの `.vue` には `<template>`、`<script setup>`、`<style scoped>` をそれぞれ最大 1 つだけ置けます。それ以外のトップレベルブロック、重複、非 setup スクリプト、非 scoped スタイル、CSS プリプロセッサーは拒否されます。

- 純粋な宣言型テンプレート（`["template"]`）では、トップレベルの静的字面マクロ `defineMeta`、`defineParams`、`definePresets`、`defineParamGroups` だけを使えます。引数に変数・関数呼び出し・動的式は書けません。マクロを取り除くと実行時スクリプトは残らず、Wasm も起動しません。
- それ以外の文や実行時 API があれば `["template", "script"]` が必要です。同じパッケージ内の複数の実行時 `<script setup>` は 1 つのパッケージ単位スクリプトにまとめられ、メモリ上限・イベント集合・`state` 名前空間を共有します。
- 配布物のスクリプトは純粋な JavaScript（`<script setup>`）でなければなりません。未変換の `lang="ts"` はインポート時にも実行時にも拒否されます。
- 純粋な JS テンプレートに `import` は不要です。TypeScript 経路では `@nanatype/vue` からの宣言・型のインポートだけをサポートし、書き出し時に削除します。それ以外のモジュールインポートは非対応です。

### `defineMeta`

引数は静的字面です。既定サイズは 480 × 140、既定 `overscan` は 12 です。

| フィールド | 内容 |
| --- | --- |
| `name`、`description` | ローカライズ表示名。`name` はテンプレート ID ではない |
| `default_size` | `[幅, 高さ]`。幅 160〜4096、高さ 48〜4096 |
| `overscan` | 外周の透明余白。0〜256 論理ピクセル |
| `fit` | `"reflow"`（既定）は小さい窓で再レイアウト。`"scale"` は設計サイズで配置後に均一縮小 |
| `supports_vertical` | 縦書き対応の宣言 |
| `overrides` | 対象テンプレート ID（省略可）。スキン同梱の上書きでは必須パラメーター検証に使用。外部テンプレートはファイル名で登録 |

### パラメーター、プリセット、グループ

`defineParams` は最大 64 個、`defineParamGroups` は最大 16 個、`definePresets` は最大 32 個です。テンプレートからは `param.<id>` で参照し、変更はオーバーレイごとに保存され即時再描画されます。

| `type` | 必須・任意フィールド |
| --- | --- |
| `bool` | 真偽値の `default` |
| `number` | `default`、`min`、`max` が必須で `min < max`。`step`、`unit` は任意。既定値は範囲内かつステップ格子上 |
| `color` | 16 進色の `default`。`alpha` は任意 |
| `enum` | `default` と 1〜16 件の `options`。各項目に `id` と任意のローカライズ `name` |
| `text` | `default`。`max_len` は書記素クラスター単位で 1〜64（既定 64）、`allow_empty` は任意 |

全項目に `name`、`description`、`order`、`group` を書けます。`group` は `defineParamGroups` で先に宣言します。プリセットの `values` は宣言済みパラメーターだけを参照し、省略項目は既定値のままです。

```vue
<script setup>
defineMeta({ name: "字幕カード", default_size: [480, 96], fit: "scale" });

defineParamGroups({
  typography: { name: { "ja-JP": "テキスト", "en-US": "Text" }, order: 1 },
});

defineParams({
  size: {
    type: "number",
    default: 28,
    min: 16,
    max: 72,
    step: 1,
    group: "typography",
    name: { "ja-JP": "文字サイズ", "en-US": "Size" },
  },
});
</script>

<template>
  <NanaPanel>
    <Text role="body" :size="param.size">{{ stream.caption.text }}</Text>
  </NanaPanel>
</template>
```

`v-if`、`:src`、`bind`、`id` など構造やデータ元を変える属性にユーザーパラメーターは使えません。コンパイラーはパラメーターの許容範囲全体についてバインディングを検証し、合法な値のどれかで不正になるテンプレートを拒否します。

### コンポーネントとレイアウトプリミティブ

**Skin Kit v1 の 12 ホストコンポーネント**は、現在のスキンが所有する表面、テキストロール、バリアント、密度を提供します。タグは PascalCase、kebab-case、snake_case に対応します。主な `variant` は `default`、`muted`、`accent`、`warning`、`danger`、`subtle`、`density` は `compact`、`normal`、`roomy` です。

| コンポーネント | 用途 |
| --- | --- |
| `NanaFrame` | スキンが描く最上位フレーム |
| `NanaPanel` | タイトルとフッタースロットを持つパネル |
| `NanaCard` | leading/title/trailing/footer を持つカード |
| `NanaBadge` | `label`/`text` または既定内容のピル |
| `NanaProgress` | `value`、`max`/`max_bind`、`thickness` のバー／リング |
| `NanaDivider` | 水平・垂直の区切り線 |
| `NanaAvatar` | 頭文字フォールバック付きアバター |
| `NanaHeader` | 見出し、副題、前後スロット |
| `NanaListItem` | リスト項目コンテナー |
| `NanaAlert` | 強調通知・感謝アラート |
| `NanaStat` | ラベル、値、差分 |
| `DisplayTrack` / `RichTextReveal` | ホスト標準の台詞ボックスを描画する内蔵プリミティブ。`<DisplayTrack single-line>` と書くと、それを実行するウィンドウが1行字幕バーとして描画されます（内蔵テンプレート `nanatype.subtitle_line` がこの書き方です） |
| `LogFeed` | ホスト標準の履歴・弾幕ログを描画する内蔵プリミティブ。`feed="history"` / `"danmaku"` |
| `NanaCanvas` | `id` で参照する制限付き 2D キャンバス |

**実行時テンプレートコンパイラーが受け付けるレイアウト・内容プリミティブは次のものだけです:** `Row`、`Col`/`Column`、`Box`、`Marquee`、`Spacer`、`Text`、`RichText`、`Image`（`img`）。`.row`、`.col`、`.marquee` クラス付き `div` も各スタックになります。`span`、`p` は `Text` と同じです。現在の Vue コンパイラーには独立した `Overlay`、`Progress`、`Badge`、`Divider` エイリアスや、削除済みの `DialogueFrame`/`LogFrame` 部品、`Decor`、`Shader`、`Component` タグはありません。対応する `Nana*` を使ってください。

### テンプレート構文のサブセット

- ディレクティブは `v-if`、`v-else-if`、`v-else`、`v-for`、`:prop`/`v-bind:prop`、`@click`/`v-on:click` のみです。未知の `v-*` はエラーになります。
- `v-for="item in chat.messages"` または `v-for="(item, idx) in list"` はリストを作ります。`:key`、`gap`、`direction="row|column"`、`reverse`、`max-items` に対応します。`item.*` は項目サブツリー内だけで有効です。
- テキストは `{{ binding.path }}` または `{{ binding.path | formatter }}` のみです。関数呼び出し、算術、任意の Vue 式は書けません。フォーマッターは `int`、`percent`、`mm:ss`、`upper`、`lower` です。テキスト中の `{{ ... }}` は補間として解析されるため、文字通りの波括弧が必要ならスクリプト状態の文字列にしてください。
- 条件はバインディングパス、真偽値・数値・文字列リテラル、`!`、`&&`、`||`、括弧、`==`、`!=` のみです。
- `@click` は `Nana*` コンポーネントに付け、`defineCommand` の ID を書きます。任意のインライン JavaScript は書けません。
- `width`、`height`、`min/max-width/height`、`flex-grow`、`flex-shrink`、`padding`、`margin`、`gap`、`align`、`justify`、`wrap`、`opacity`、`rotate`、`clip` を属性で指定できます。サイズは px、`%`、`auto`、`fill` に対応します。

### 制限付き `<style scoped>`

単一クラスセレクター（`.counter-panel` など）だけを使えます。要素に複数クラスを付けると属性順にマージされます。許可プロパティーは次のとおりです。

`width`、`height`、`min-width`、`max-width`、`min-height`、`max-height`、`padding`、`margin`（各辺を含む）、`gap`、`flex-grow`、`flex-shrink`、`align-items`、`justify-content`、`overflow: hidden|visible`、`position: static|relative|absolute`、`top/right/bottom/left`、`inset`、`z-index`、`opacity`、`border-radius`、`color`。

テンプレートが `Nana*` コンポーネントに書いた `padding` はスキンより優先されます。書かなければスキンの余白が使われます。枠や角飾りに必要な余白は常に確保されます。

背景、枠線、影、ハードコード色は、現在のスキンの Design System / Skin Kit が所有するため拒否されます。`color` は `var(--accent)`、`var(--text)`、`var(--text-muted)`、`var(--text-on-accent)`、`var(--sc-tier-1)`〜`var(--sc-tier-6)` のみです。意味のあるコンポーネント属性や `Text` の `role` / `color` を優先してください。

`<Text light>` は、現在のスキンの光で文字を集散させます。内容が変わったときは変わった文字だけが動き、`v-if` で現れたり消えたりするときは全体が動きます。スキンに `[dialogue.reveal.light]` がない場合、高度なエフェクトがオフの場合、視差効果を減らす設定の場合は通常の文字になります。

`--accent` または `--sc-tier-1..6` を使う `<Text>` は、現在のスキンのカード地色に対するコントラストが 3:1 に満たない場合、読める程度まで自動で濃淡が調整されます。

### ホストバインディングの名前空間

テンプレートはホストスナップショット、パラメーター、スクリプト出力を直接参照できます。これらは `<template>` 内の名前であり、**`<script setup>` 内の JavaScript グローバル変数ではありません**。

| 名前空間 | 内容 |
| --- | --- |
| `dialogue.*` | 台詞ドキュメント、本文、話者、返信、立ち絵、待機・表示状態 |
| `media.*` | 曲名、アーティスト、アルバム、再生状態、カバー、長さ、進捗 |
| `lyrics.*` | 現在・次・副テキスト、間奏、行リスト、同期状態 |
| `history.*` | `items` とタイトル |
| `partner.*` | 連携相手の名前、アバター、立ち絵、接続、発話、入力中、席 |
| `chat.*` | スパチャ、サポーター、最近のメッセージ、ギフト、メンバー、累計、投票、曲リクエスト、キーワード集計 |
| `stream.*` | 手動カウンター、カウントダウン、ToDo、リアルタイム字幕、OBS 接続・シーン |
| `clock.*` | 整形時刻・日付、時分秒、曜日、Unix ミリ秒、セッション時間 |
| `param.*` | `defineParams` で宣言したテンプレートパラメーター |
| `state.*` | このパッケージが `reactive` / `exportBinding` で出力した状態 |
| `plugin.<パッケージID>.*` | 別の有効なスクリプトパッケージが出力した状態 |
| `overlay.*` | 現在のオーバーレイの幅・高さ、横・縦・単一行状態（ウィンドウのテンプレートに `<DisplayTrack single-line>` があれば単一行） |

NULL になり得るオブジェクトには通常 `has_*` 真偽値が伴います（`media.has_cover`、`media.has_track`、`chat.has_superchats`、`chat.vote.has_timer`、`stream.has_todos` など）。`chat.supporters`、`chat.messages`、`chat.superchats`、`chat.keywords`、`chat.songs`、`chat.vote.options`、`stream.todos` の項目フィールドは型宣言を参照してください。`item.*` は対応する `v-for` サブツリー内だけで使えます。

## 5. 実行時 `<script setup>` API

### リアクティブ状態と出力

```js
const state = reactive({ count: 0, label: "Ready", rows: [] });
const doubled = computed(() => state.count * 2);
exportBinding("doubled", doubled);
```

- `reactive` のトップレベルプロパティーを変更するとそのキーが印付けされ、マイクロタスク終了時に変更キーだけの増分 `state` 更新へまとめられます。
- 出力値は真偽値、有限数、文字列、またはスカラーだけを持つ平坦なオブジェクトの配列です。入れ子オブジェクトは出力できません。
- 1 更新あたり最大 64 キー、合計 32 KiB、文字列 1 本あたり 2,048 バイト、リスト最大 64 項目・各項目最大 16 スカラーフィールドです。
- `computed` は `reactive` の初期フィールドに置くか、`exportBinding(key, computedRef)` / `exportBinding(key, getter)` で出力します。

### イベント

`onEvent(type, handler)` は種類ごとの購読、`onEvent(handler)` は全イベント購読です。購読はトップレベルで行います。ホストは未購読ビットをキュー投入前に捨てます。

| `type` | ペイロード |
| --- | --- |
| `init` | なし。読み込み後に 1 回配信 |
| `line_start` | `{ id, text, markup, speaker }` |
| `line_end` | `{ id }` |
| `speaking` | `{ speaking }` |
| `expression` | `{ name, intensity? }` |
| `portrait` | `{ variant }` |
| `shake` | `{ amp, ms }` |
| `vts` | `{ action }` |
| `chat_message` | `{ platform, author, text }` |
| `danmaku` | `{ platform, author, text, guard }` |
| `superchat` | `{ platform, author, text, price }` |
| `gift` | `{ platform, author, text, gift, num, coin, price }` |
| `media_update` | `{ has_track, title, artist, album, app_name, status, playing, duration_ms, has_cover }` |
| `lyric_line` | `{ text, secondary, is_interlude }` |
| `param_change` | `{ skin }`。テンプレート値ではなく、現在のスキン ID のみ |
| `command` | `{ id, payload? }` |
| `tick` | `{ now_ms }`。通常は `onTick` を使用 |

各イベントオブジェクトには `type` も入ります。`onTick(handler, intervalMs?)` は `{ nowMs, dtMs }` を別に受け取ります。ホストの tick は 1 Hz で、`onTick`、`setInterval`、`setTimeout` の遅延は最低 1,000 ms に丸められ、グローバルタイマーは最大 16 個です。`requestAnimationFrame` / `cancelAnimationFrame` は存在しません。

### ローカルコマンド

```js
defineCommand("reset", (event) => {
  state.count = 0;
}, { label: { "ja-JP": "リセット", "en-US": "Reset" } });
```

コールバックは完全なコマンドイベント `{ type: "command", id, payload? }` を受け取ります。コマンドはパッケージページのボタンになり、`<NanaBadge @click="reset">リセット</NanaBadge>` でも呼べます。最大 64 件、ID は最大 64 バイト、ラベルは最大 256 バイトです。

### 宣言データへの問い合わせ

`useData(id, query?)` は同期呼び出しです。ネットワークやファイルにアクセスせず、有効化時にホストが検証して固定した値スナップショットを返します。`query` 省略は `{ kind: "whole" }` と同じです。

| `query.kind` | 対応形式 | 結果 |
| --- | --- | --- |
| `info` | `text` / `json` / `nthz` | 形式、バージョン、バイト数、行・項目・字形数の概要 |
| `whole` | `text` / `json` | 完全なテキストまたは JSON 値 |
| `lines` | `text` | `{ start, count }` の行文字列配列 |
| `pointer` | `json` | RFC 6901 ポインターの値 |
| `slice` | `json` | ポインター下の配列・オブジェクトを `{ start, count }` で切り出し。オブジェクトは `{ key, value }` 行 |
| `glyph` | `nthz` | 1 Unicode 文字の `{ strokes, medians }`。なければ `null` |

1 ディスパッチあたり最大 8 クエリー、クエリーのシリアライズ後は最大 1 KiB、1 結果は最大 64 KiB、合計最大 120 KiB、結果の入れ子は最大 32 段、`lines` / `slice` は 1 ページ最大 1,024 行、ポインターは最大 1 KiB です。上限超過は例外になるため、巨大ファイルをイベントごとに全体取得せず、範囲を絞ってください。

### Canvas

`drawCanvas` の `id` は `<NanaCanvas id="...">` と一致させます。

```js
drawCanvas("meter", 240, 24, (ctx) => {
  ctx.clear([0, 0, 0, 0]);
  ctx.rect(0, 0, 120, 24, "#3c96d2", 6);
  ctx.circle(12, 12, 6, [255, 255, 255, 255]);
  ctx.line(0, 12, 240, 12, "#ffffff", 2);
  ctx.polyline([[0, 0], [24, 12], [0, 24]], "#ffb000", 2, false);
  ctx.text(8, 18, "24 fps", [255, 255, 255, 255], 14);
});

const ctx = drawCanvas("other", 160, 96);
ctx.roundRect(0, 0, 160, 96, 12, "#1f2937");
```

- メソッド: `clear(color?)`、`rect(x, y, w, h, color, radius?)`、`roundRect(x, y, w, h, radius, color)`、`circle(cx, cy, r, color)`、`line(x1, y1, x2, y2, color, width?)`、`polyline(points, color, width?, closed?)`、`text(x, y, str, color, size?)`。
- 色は 0〜255 の `[r, g, b, a]`、または `#rgb` / `#rgba` / `#rrggbb` / `#rrggbbaa`。
- 1 更新あたり最大 2,048 描画命令、256 KiB、16 個のダーティー Canvas。折れ線は最大 256 点、テキスト 1 件は最大 2,048 バイトです。ホストへは命令ごとの JSON ではなく、1 つのバイナリ `NCAN` バッファーで渡します。

### ログ

`console.debug/info/warn/error(...)` と `nana.log(level, message)` は同じ経路です。`level` は `debug`、`info`、`warn`、`error` のみです。1 ディスパッチで最大 16 行・各行 512 バイトを保持し、残りは破棄数として記録します。ホストはさらに 1 パッケージあたり毎秒最大 10 行に制限します。`debug`/`info` は詳細ログが有効なときだけ記録されます。URL クエリー、Cookie、トークン、ホームディレクトリーは秘匿化されます。チャットの秘密情報や認証情報を自ら出力しないでください。

## 6. パッケージ化、TypeScript、検証

### `.ntpkg` の作成

`.ntpkg` は Deflate 圧縮された ZIP で、`package.toml` をアーカイブ直下、または 1 つのラッパーフォルダー直下に置きます。名前は一意で、大文字小文字だけの衝突は不可です。サンプルアーカイブを手で編集せず、`docs/examples/*-plugin/` を変更したら次を実行します。

```powershell
python scripts/assets/package-example-plugins.py
```

書き出しには依存閉包を `dependencies/<パッケージID>/` に同梱でき、リソースのライセンスファイルも含まれます。パッケージフォルダーは直接インポートでき、`.ntpkg` は配布用です。

### TypeScript 宣言と型除去

エディターの型補完は [`packages/nanatype-vue/nanatype-vue.d.ts`](../../packages/nanatype-vue/nanatype-vue.d.ts) を参照します。配布する `.vue` は監査可能な読みやすい純粋な JavaScript（`<script setup>`）で記述します。

```powershell
cargo test -p nanatype-template -p nanatype-skin
```

実行時は未変換の `lang="ts"` を意図的に拒否し、一般的な ES モジュールインポートも QuickJS へ解決しません。最も簡単な制作方法は純粋な JavaScript です。Rust の書き出しツールでは `PackageProject::strip_typescript()` / `export()` を利用できます。

### ローカル検証

Node.js や Lua のインストールは不要です。フォルダーまたはアーカイブを検証します。

```powershell
cargo run -p nanatype-skin --example check_package -- docs/examples/counter-plugin
cargo run -p nanatype-skin --example check_package -- docs/examples/phrase-plugin.ntpkg
cargo test -p nanatype-template -p nanatype-skin
cargo test -p nanatype-plugins
```

切り分けの順序:

1. 厳密な `package.toml` キー、ケイパビリティと内容の一致、パス、依存を確認します。
2. 各 SFC のブロック、タグ、ディレクティブ、パラメーター、512 KiB / 128 ノード上限を確認します。
3. `runtime script statements are not allowed` は、実行時文を消して宣言型にするか、`["template", "script"]` を宣言します。
4. UI やデータが更新されない場合は、トップレベル購読、`[script].reads` 宣言、Canvas ID の一致、出力値の型を確認します。

## 7. セキュリティ、同意、署名

- **実行前に審査。** `script` を含むパッケージだけが実行同意を必要とします。スキン、純粋なテンプレート、リソース、シェーダーはインポート・選択・プレビューでスクリプトを起動しません。初回有効化では作者、日付、ライセンス、許諾対象、スクリプト入口、コマンド、状態バインディング、読み取り可能データとその出所・ライセンス・サイズ、パッケージ位置、署名状態、内容指紋を表示します。ユーザーが信頼できる出所を自分で確認してから開始します。
- **プロセス内 QuickJS-NG サンドボックス。** アプリは固定の `crates/plugins/runtime/quickjs-ng.wasm` を Wasmtime で AOT コンパイルします。各プラグインは独立した `Store` と線形メモリー上限（既定 8 MiB、`[script].memory_mb` で 2〜16 MiB）を持ち、単一のバックグラウンドスケジューラースレッドと 2 ms 周期で休眠する Epoch ウォッチドッグを共有します。待機時の CPU 使用はゼロです。インタープリターのインポートは読み取り専用の `nanatype::host_data_query` だけで、WASI のファイル・ネットワーク・時計・プロセス・環境権限はありません。
- **実行上限。** 既定はイベントあたり fuel 100,000,000、初期化 500,000,000、イベント締切約 50 ms、初期化約 200 ms、プラグインごとのイベントキュー 32 件です。タイムアウト、fuel 枯渇、OOM、実行時 trap が 3 回連続するとパッケージ単位のサーキットブレーカーが開き、そのパッケージだけを停止します。Trap とタイムアウトでは破損した VM メモリーを即座に破棄します。詳細は[プラグインの性能・予算・隔離](../plugin-performance.md)を参照してください。
- **ケイパビリティ境界。** スクリプトにネットワーク、ファイル、外部プロセス、クリップボード、アカウント、認証情報、永続ストレージの API はなく、ネイティブモジュール、バイトコード、ホストメモリーも読み込めません。購読したホストイベントを処理し、宣言データを値として読み、制限付きのテンプレート・Canvas・コマンド出力を返すだけです。
- **完全性シール。** 任意の `package.integrity.json` は、保護ポリシー、ファイル一覧、保護対象の BLAKE3 ダイジェストを Ed25519 で署名します。`package.toml` は必ず保護対象です。有効な署名は内容が公開鍵と一致することだけを示し、実在の作者を認証せず、暗号化や DRM でもありません。秘密鍵は macOS キーチェーンや Windows DPAPI など OS の保護ストレージだけに保存します。
- **内容変更で同意失効。** 同意はパッケージと依存閉包の BLAKE3 指紋に結び付き、同意ポリシーバージョン（現在 2。宣言データ読み取りを追加）の対象です。内容、依存、保護ポリシー、能力範囲が変わると以前の同意は失効します。無効化すると同意は取り消され、実行中のパッケージや依存を変更するとスクリプトが停止して再審査が必要です。

完全な設計と測定結果は[統合パッケージ設計](../package-design.md)、[プラグインの性能・予算・隔離](../plugin-performance.md)、[スキン形式](../skins.md)を参照してください。

[简体中文](plugins.md) · [English](en/plugins.md) · [日本語](ja/plugins.md)

# 插件、模板与统一包制作指南

本指南面向皮肤作者、模板作者和脚本插件作者，以当前 NanaType 1.0 的**统一 `.ntpkg` 包、Schema 4 / Skin Kit v1 和进程内 QuickJS-NG 脚本运行时**为准。它说明如何从空目录做出一个可导入、可预览、可审查的包，以及哪些能力不能越过宿主边界。

页面里的接口与限额由源码直接约束；字段类型的完整声明见 [`@nanatype/vue`](../packages/nanatype-vue/nanatype-vue.d.ts)。让 AI 助手按固定流程生成或审查插件，可使用仓库内的[插件制作技能](../.agents/skills/nanatype-plugin-authoring/SKILL.md)。

## 1. 先选择包类型

一个包可以只做一件事，也可以组合多种能力。`package.toml` 的 `capabilities` 必须与目录内真实内容一致：

| `capabilities` | 用途 | 包内内容 |
| --- | --- | --- |
| `["template"]` | 纯声明式场景模板 | `templates/*.vue`；只含静态宏时为零 Wasm |
| `["template", "script"]` | 带交互逻辑的模板插件 | `templates/*.vue`，其中至少一副 `<script setup>` 含运行时语句 |
| `["resources"]` | 附加图片、字体或数据文件 | 至少一个非清单资源；数据还需 `[data.<id>]` |
| `["skin"]`（附模板时再加 `template` 或 `script`） | 皮肤包，也可附带自有模板 | `skin.ntcss`、可选的功能配置 `skin.toml` 与样式素材 |
| `["sounds"]` | 音效包 | `sounds.toml` 与音频文件 |

当前格式固定为 `format = 1`、`schema = 4`。旧 `.ntskin`、旧 TOML 模板和 Lua `main.lua` 都不再支持。

最小模板插件目录：

```text
example.counter/
├── package.toml
└── templates/
    └── counter.vue
```

`templates/` 下文件的主名就是模板 ID，例如 `counter.vue` 注册为 `counter`。外部模板要替换标准模板时，应直接使用目标 ID 作为文件名，例如 `templates/nanatype.now_playing.vue`。

## 2. 快速开始：台词计数器

下面的包同时演示参数、Skin Kit 组件、响应式状态、事件订阅、本地命令和二进制 Canvas。运行它不需要额外资源或 `[script]` 表。

```toml
# package.toml
format = 1
schema = 4
id = "example.counter"
version = "1.0.0"
capabilities = ["template", "script"]
name = { zh-CN = "台词计数器", en-US = "Line counter" }
description = { zh-CN = "统计已播放台词", en-US = "Counts played lines" }
author = "你的名字"
license = "MIT"
created_at = "2026-12-16"
licensed_to = "所有用户"
```

```vue
<!-- templates/counter.vue -->
<script setup>
defineMeta({
  name: { "zh-CN": "台词计数器", "en-US": "Line counter" },
  default_size: [320, 156],
  overscan: 6,
  fit: "scale",
});

defineParams({
  title: {
    type: "text",
    default: "LINE COUNTER",
    order: 1,
    name: { "zh-CN": "标题", "en-US": "Title" },
  },
  show_meter: {
    type: "bool",
    default: true,
    order: 2,
    name: { "zh-CN": "显示进度条", "en-US": "Show meter" },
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
  label: { "zh-CN": "重置计数", "en-US": "Reset counter" },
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
      <NanaBadge variant="accent" @click="reset">重置</NanaBadge>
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

导入并查看：

1. 打开 **设置 › 插件与资源包**，用“导入包”选择包目录或 `.ntpkg`。导入只校验，不执行脚本。
2. 打开脚本包的开关，核对来源、作者、许可证、声明数据、命令、绑定与内容指纹，勾选可信来源确认后，再点“同意并启动此插件”。
3. 启用后，**插件与资源包**页会显示该包声明的命令按钮和模板预览。要让模板成为独立画面，到 **设置 › 外观与播放 › 皮肤与组件 › 添加组件** 选择对应模板；模板参数在选中这个组件后的「模板」里调整，点「应用到画面」后生效，按组件单独保存。

更完整的可导入示例位于 [`docs/examples/counter-plugin/`](examples/counter-plugin/) 与 [`docs/examples/phrase-plugin/`](examples/phrase-plugin/)；对应压缩包是同目录下的 `counter-plugin.ntpkg` 和 `phrase-plugin.ntpkg`。

## 3. 包清单、依赖与限额

### `package.toml`

根键严格解析，拼错的键、未知键和不一致的能力声明都会阻止导入。

| 字段 | 说明 |
| --- | --- |
| `format = 1`、`schema = 4` | 当前唯一格式 |
| `id` | 包 ID，1–64 字节；以小写字母或数字开头，仅含小写字母、数字、`.`、`_`、`-`，不能以 `.` 结尾或包含 `..` |
| `version` | 精确三段数字版本，如 `1.0.0`；依赖也必须是精确版本 |
| `capabilities` | 上述五种能力的非空组合 |
| `name`、`description` | 字符串或语言映射，如 `{ zh-CN = "…", en-US = "…" }` |
| `author`、`license`、`licensed_to` | 作者、许可证和授权对象；不要留空冒充已声明信息 |
| `created_at` | 可选，必须是有效日期 `YYYY-MM-DD` |
| `min_app`、`base`、`preview`、`tags`、`catalogue_order`、`derived_from` | 可选元数据；`base` 用于皮肤继承，`derived_from` 用于标识未签名派生副本 |

依赖写在同一张表内，引用必须出现在已声明的闭包中：

```toml
[dependencies]
"example.words" = "1.2.0"
"example.shared" = "1.0.4"
```

一个包最多声明 32 个依赖。包内路径始终是相对路径；跨包资源写作 `pkg:example.shared/images/paper.png`；内置字体写作 `builtin:fonts/LXGWWenKai-Regular.ttf`。路径不能越出根目录，依赖不能缺失、循环、冲突或使用版本通配符。

### `[script]`

只有脚本包可声明 `[script]`；它是可选的，缺省时不能读取数据，内存上限为 8 MiB。

```toml
[script]
reads = ["phrases", "pkg:example.words/common"]
memory_mb = 8
```

- `reads`：最多 32 个去重引用；每项必须指向本包 `[data.<id>]` 或某个直接声明的依赖包内的数据。
- `memory_mb`：2–16，省略为 8。

### `[data.<id>]`

数据格式由声明决定，绝不按扩展名猜测。支持 `text`、`json`、`nthz`，版本都是 `1`：

```toml
[data.phrases]
path = "data/phrases.json"
format = "json"
format_version = 1
source = "作者自制"
license = "MIT"
constraints = {
  type = "object",
  required = ["phrases"],
  max_depth = 4,
  max_items = 100,
  max_string = 256,
}
```

- 数据项必须提供非空的 `source` 与 `license`；一个包最多 64 项。
- `text`：UTF-8，原始大小上限 4 MiB，最多 1,000,000 行。
- `json`：原始大小上限 8 MiB；`constraints` 只用于 JSON，可用 `type`、`required`、`max_depth`、`max_items`、`max_string`、`number_range`。
- `nthz`：笔顺容器，单文件上限 32 MiB，导入时校验全部块和笔顺。
- 导入时完整校验所有包内及依赖数据；脚本一次分发按声明的 `reads` 只能查询到这些数据的值副本。

### 包体预算

- 单个包及依赖闭包中的文件最多 4,096 个，总大小最多 256 MiB，单文件最大 64 MiB。
- `package.toml` 最多 64 KiB；每个 `.vue` 最多 512 KiB；一个包最多 16 个模板。
- 每个模板最多 128 个节点、16 层嵌套；条件最多 8 层；每个文本节点最多 16 个插值占位。
- 每个包的运行时脚本源码合计最多 128 KiB，单条事件/消息编码最多 256 KiB。
- 不允许符号链接、大小写碰撞或 Windows 设备保留名文件。

## 4. 编写 Vue SFC 模板

### 文件结构与脚本模式

一个 `.vue` 最多包含一个 `<template>`、一个 `<script setup>` 和一个 `<style scoped>`；顶层其他块、重复块、非 `setup` 脚本、非 `scoped` 样式和 CSS 预处理器都会被拒绝。

- 纯声明式模板（`["template"]`）只允许顶层静态字面量宏 `defineMeta`、`defineParams`、`definePresets`、`defineParamGroups`。参数不能是变量、函数调用或动态表达式；提取宏后不留下运行时脚本，也不启动 Wasm。
- 只要含其他语句或运行时 API，就声明 `["template", "script"]`。同一包内多个带运行时 `<script setup>` 的模板会合成一个包级脚本实例，共用一个内存上限、事件集合和 `state` 命名空间。
- 归档中的脚本必须是纯 JavaScript（`<script setup>`）；导入和运行时会拒绝尚未转译的 `lang="ts"`。
- 纯 JS 模板不需要写 `import`。TypeScript 流程只支持从 `@nanatype/vue` 引入类型/声明 API，导出时这些导入会被删除；其他模块导入不受支持。

### `defineMeta`

参数必须是静态字面量，默认尺寸为 480 × 140，`overscan` 默认 12：

| 字段 | 含义与范围 |
| --- | --- |
| `name`、`description` | 本地化展示文本；`name` 不是模板 ID |
| `default_size` | `[宽, 高]`，宽 160–4096、高 48–4096 |
| `overscan` | 外扩透明边距，0–256，单位逻辑像素 |
| `fit` | `"reflow"`（默认，小窗口重新排版）或 `"scale"`（按设计尺寸排版后整体等比缩小） |
| `supports_vertical` | 是否声明支持竖排 |
| `overrides` | 可选目标模板 ID；皮肤内覆盖模板据此检查必需参数，独立外部模板仍按文件名注册 |

### 参数、预设与分组

`defineParams` 最多 64 项，`defineParamGroups` 最多 16 组，`definePresets` 最多 32 个。参数在模板中写成 `param.<id>`，用户修改后按当前悬浮窗保存并立即重绘。

| `type` | 必填/可选字段 |
| --- | --- |
| `bool` | `default` 为布尔值 |
| `number` | `default`、`min`、`max` 必填且 `min < max`；可选 `step`、`unit`；默认值必须落在范围和步进格上 |
| `color` | `default` 为十六进制颜色；`alpha` 可声明是否允许半透明 |
| `enum` | `default`、`options`（1–16 项，每项有 `id` 和可选本地化 `name`） |
| `text` | `default`；可选 `max_len`（按字素簇计，1–64，缺省 64）与 `allow_empty` |

所有参数还可写 `name`、`description`、`order` 和 `group`；`group` 必须先由 `defineParamGroups` 声明。预设的 `values` 只能包含已声明参数，未写出的参数继续使用默认值。

```vue
<script setup>
defineMeta({ name: "字幕卡片", default_size: [480, 96], fit: "scale" });

defineParamGroups({
  typography: { name: { "zh-CN": "文字", "en-US": "Text" }, order: 1 },
});

defineParams({
  size: {
    type: "number",
    default: 28,
    min: 16,
    max: 72,
    step: 1,
    group: "typography",
    name: { "zh-CN": "字号", "en-US": "Size" },
  },
});
</script>

<template>
  <NanaPanel>
    <Text role="body" :size="param.size">{{ stream.caption.text }}</Text>
  </NanaPanel>
</template>
```

决定结构或数据来源的属性不能接用户参数：如 `v-if`、`:src`、`bind`、`id`。编译器会把每个参数绑定点代入整个取值范围校验；只要某个合法取值会让模板非法，导入就会报错。

### 组件与布局原语

**Skin Kit v1 的 12 个宿主组件**提供当前皮肤的统一表面、文字角色、变体与密度。标签可用 PascalCase、kebab-case 或 snake_case，`variant` 常用 `default`、`muted`、`accent`、`warning`、`danger`、`subtle`，`density` 为 `compact`、`normal`、`roomy`：

| 组件 | 用途 |
| --- | --- |
| `NanaFrame` | 皮肤提供的最外层画面容器 |
| `NanaPanel` | 带标题与页脚槽位的面板 |
| `NanaCard` | 带 leading / title / trailing / footer 的卡片 |
| `NanaBadge` | 胶囊标签，可用 `label` / `text` 或默认内容 |
| `NanaProgress` | 条形或环形进度，支持 `value`、`max` / `max_bind`、`thickness` |
| `NanaDivider` | 横线或竖线 |
| `NanaAvatar` | 头像、姓名首字回退与描边 |
| `NanaHeader` | 标题、副标题与前导/尾随槽位 |
| `NanaListItem` | 列表项容器 |
| `NanaAlert` | 强调提示或感谢弹窗 |
| `NanaStat` | 标签、主数值和变化值 |
| `DisplayTrack` / `RichTextReveal` | 宿主标准对话渲染器的内置声明式原语；`<DisplayTrack single-line>` 让运行它的窗口画成单行字幕条（内置模板 `nanatype.subtitle_line` 就是这样写的） |
| `LogFeed` | 宿主标准历史/弹幕日志渲染器的内置声明式原语；`feed="history"` 或 `"danmaku"` |
| `NanaCanvas` | 绑定 `id` 的受限 2D 画布 |

**布局与内容原语**只有：`Row`、`Col` / `Column`、`Box`、`Marquee`、`Spacer`、`Text`、`RichText`、`Image`（也可写 `img`）。`div` 可带 `.row` / `.col` / `.marquee` 类代替同名栈容器，`span`、`p` 等同 `Text`。当前 Vue 编译器不支持独立 `Overlay`、`Progress`、`Badge`、`Divider` 别名，也不支持旧的 `DialogueFrame` / `LogFrame` 部件、`Decor`、`Shader`、`Component` 标签；请改用对应 `Nana*` 组件。

组件使用示例：

```vue
<NanaPanel title="正在播放">
  <Col gap="10">
    <NanaHeader :title="media.title" :subtitle="media.artist" />
    <NanaProgress :value="media.progress" thickness="5" />
    <template #footer>
      <Text role="caption">{{ media.status }}</Text>
    </template>
  </Col>
</NanaPanel>
```

### 模板语法子集

- 指令只支持 `v-if`、`v-else-if`、`v-else`、`v-for`、`:prop` / `v-bind:prop`、`@click` / `v-on:click`；其他 `v-*` 一律报错。
- `v-for="item in chat.messages"` 或 `v-for="(item, idx) in list"` 生成列表；支持 `:key`、`gap`、`direction="row|column"`、`reverse`、`max-items`。`item.*` 只能在列表项子树中使用。
- 文本只能写 `{{ binding.path }}` 或 `{{ binding.path | formatter }}`，不能写函数调用、算术或任意 Vue 表达式。格式化器只有 `int`、`percent`、`mm:ss`、`upper`、`lower`。文本中的 `{{ ... }}` 都会按插值解析；确实需要显示字面花括号时，请把它放进脚本状态字符串。
- 条件表达式只支持绑定路径、布尔/数字/字符串字面量、`!`、`&&`、`||`、括号、`==`、`!=`。
- `@click` 只挂在 `Nana*` 组件上，其值填写 `defineCommand` 声明的命令 ID，不写任意内联 JavaScript。
- NanaUI 风格布局属性可写在标签或 `.class` 中：`width`、`height`、`min/max-width/height`、`flex-grow`、`flex-shrink`、`padding`、`margin`、`gap`、`align`、`justify`、`wrap`、`opacity`、`rotate`、`clip`；尺寸支持数字像素、`px`、`%`、`auto`、`fill`。

### 受限 `<style scoped>`

样式只接受单类选择器 `.name`，同一元素多个类按出现顺序合并。允许的属性仅包括：

`width`、`height`、`min-width`、`max-width`、`min-height`、`max-height`、`padding`、`margin`（及对应单边属性）、`gap`、`flex-grow`、`flex-shrink`、`align-items`、`justify-content`、`overflow: hidden|visible`、`position: static|relative|absolute`、`top/right/bottom/left`、`inset`、`z-index`、`opacity`、`border-radius`、`color`。

模板给 `Nana*` 组件写的 `padding` 优先于皮肤；不写则使用皮肤的内边距。边框与角饰需要的空间始终保留。

背景、边框、阴影和硬编码颜色会被拒绝，因为它们属于当前皮肤的 Design System / Skin Kit。`color` 只接受 `var(--accent)`、`var(--text)`、`var(--text-muted)`、`var(--text-on-accent)`、`var(--sc-tier-1)` 至 `var(--sc-tier-6)`；文字角色优先用组件或 `Text` 的 `role`、`color` 语义属性表达。

`<Text light>` 让文字用当前皮肤的光点聚散：内容改变时只有变了的字动，随 `v-if` 出现或消失时整段聚散。皮肤没有 `[dialogue.reveal.light]`、关闭高级效果或减少动态效果时，就是普通文字。

`<Text>` 使用 `--accent` 或 `--sc-tier-1..6` 时，如果在当前皮肤的卡片底色上对比度不足 3:1，会自动调深或调亮到刚好可读。

### 宿主绑定命名空间

模板可直接读取宿主快照、参数和脚本导出状态；这些名称在 `<template>` 中有效，**不是 `<script setup>` 内的 JavaScript 全局变量**。

| 命名空间 | 内容 |
| --- | --- |
| `dialogue.*` | 当前台词文档、文本、说话人、引用回复、立绘、等待/显示状态 |
| `media.*` | 标题、作者、专辑、播放状态、封面、时长与进度 |
| `lyrics.*` | 当前行/下一行/辅助文本、是否为间奏、逐行列表与同步状态 |
| `history.*` | 历史列表 `items` 与标题 |
| `partner.*` | 连麦/联动伙伴的姓名、头像、立绘、连接、说话、输入中与座位 |
| `chat.*` | 醒目留言、支持者、最近消息、礼物、上舰、累计值、投票、点歌与关键词统计 |
| `stream.*` | 主播计数器、倒计时、待办、实时字幕、OBS 连接与场景 |
| `clock.*` | 时间、日期、时分秒、星期、Unix 毫秒与会话时长 |
| `param.*` | 当前模板由 `defineParams` 声明的参数 |
| `state.*` | 本包脚本通过 `reactive` / `exportBinding` 导出的状态 |
| `plugin.<包ID>.*` | 另一个已启用脚本包导出的状态（字段由那个包声明） |
| `overlay.*` | 当前悬浮窗的宽高、横竖排与单行状态（窗口模板含 `<DisplayTrack single-line>` 时为单行） |

可空对象通常同时提供 `has_*` 布尔字段，例如 `media.has_cover`、`media.has_track`、`chat.has_superchats`、`chat.vote.has_timer`、`stream.has_todos`。`chat.supporters`、`chat.messages`、`chat.superchats`、`chat.keywords`、`chat.songs`、`chat.vote.options`、`stream.todos` 等列表项字段见类型声明。胶囊、条目或列表项自身的 `item.*` 只在对应 `v-for` 子树上使用。

## 5. 编写 `<script setup>` 运行时逻辑

### 响应式状态与导出

```js
const state = reactive({ count: 0, label: "Ready", rows: [] });
const doubled = computed(() => state.count * 2);
exportBinding("doubled", doubled);
```

- 修改 `reactive` 顶层的属性会标记对应键，微任务结束时合并成一次 `state` 增量；只发送变化的键。
- 模板可绑定标量（布尔、有限数字、字符串）或“扁平对象数组”（最多 64 项，每项最多 16 个标量字段）。不能导出嵌套对象。
- 单次更新最多 64 个绑定键、合计 32 KiB；单字符串最多 2,048 字节。
- `computed` 可以赋给 `reactive` 的初始字段，或通过 `exportBinding(key, computedRef)` / `exportBinding(key, getter)` 导出。

### 事件

`onEvent(type, handler)` 按事件类型订阅；`onEvent(handler)` 等价于通配订阅。应在顶层订阅，宿主按已订阅位掩码在入队前丢弃未订阅事件。

| `type` | 载荷字段（JSON 风格） |
| --- | --- |
| `init` | 无；脚本加载后自动分发一次 |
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
| `param_change` | `{ skin }`；仅告知当前皮肤 ID，不含模板参数值 |
| `command` | `{ id, payload? }` |
| `tick` | `{ now_ms }`；通常改用 `onTick` |

每个事件对象还带有 `type` 字段。`onTick(handler, intervalMs?)` 的回调单独接收 `{ nowMs, dtMs }`。宿主以 1 Hz 调度 tick；`onTick` 的间隔和全局 `setInterval` / `setTimeout` 延迟都至少钳制到 1,000 ms，最多同时存在 16 个此类定时器。`requestAnimationFrame` / `cancelAnimationFrame` 不存在。

### 本地命令

```js
defineCommand("reset", (event) => {
  state.count = 0;
}, { label: { "zh-CN": "重置", "en-US": "Reset" } });
```

回调收到完整命令事件 `{ type: "command", id, payload? }`。命令会出现在插件包页面的按钮中，也可在模板中写 `<NanaBadge @click="reset">重置</NanaBadge>`。最多声明 64 条，ID 最长 64 字节，标签最长 256 字节。

### 声明数据查询

`useData(id, query?)` 是同步调用，不发网络请求、不读文件，只把宿主在启用时校验并固定的数据值交给脚本。`query` 省略时等价于 `{ kind: "whole" }`：

| `query.kind` | 适用范围 | 结果 |
| --- | --- | --- |
| `info` | `text` / `json` / `nthz` | 格式、版本、字节数与项目/行/字符数摘要 |
| `whole` | `text` / `json` | 完整文本或 JSON 值 |
| `lines` | `text` | `{ start, count }` 返回行字符串数组 |
| `pointer` | `json` | RFC 6901 指针指向的值 |
| `slice` | `json` | 指针下数组或对象的 `{ start, count }` 切片；对象返回 `{ key, value }` 列表 |
| `glyph` | `nthz` | 单个 Unicode 字符的 `{ strokes, medians }`；无此字时返回 `null` |

单次分发最多 8 次查询；查询对象序列化后不超过 1 KiB，单结果不超过 64 KiB，整次分发合计不超过 120 KiB；结果最多 32 层；`lines` / `slice` 每页最多 1,024 项；RFC 6901 指针最长 1 KiB。超出预算会抛错，应缩小查询范围，而不是在事件中反复拉取整份大文件。

### Canvas

`drawCanvas` 支持以下形式，`id` 必须与模板里 `<NanaCanvas id="...">` 一致：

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

- 方法：`clear(color?)`、`rect(x, y, w, h, color, radius?)`、`roundRect(x, y, w, h, radius, color)`、`circle(cx, cy, r, color)`、`line(x1, y1, x2, y2, color, width?)`、`polyline(points, color, width?, closed?)`、`text(x, y, str, color, size?)`。
- 颜色可写 `[r, g, b, a]`（各 0–255）或 `#rgb` / `#rgba` / `#rrggbb` / `#rrggbbaa`。
- 每帧合计最多 2,048 条绘制命令、256 KiB 缓冲、最多 16 个脏画布；单条折线最多 256 个点，单条文本最多 2,048 字节。更新通过一个 `NCAN` 二进制缓冲交给宿主，不需要逐条 JSON。

### 日志

`console.debug/info/warn/error(...)` 与 `nana.log(level, message)` 等价。级别只接受 `debug`、`info`、`warn`、`error`。每次分发最多保留 16 行、每行 512 字节，多余行计数并丢弃；宿主再限制为每插件每秒最多 10 行。`debug` / `info` 仅在“详细日志”打开时记录；日志会脱敏 URL 查询串、Cookie、令牌与主目录。不要主动输出聊天隐私或凭据。

## 6. 打包、TypeScript 与验证

### 制作 `.ntpkg`

`.ntpkg` 是 Deflate 压缩的 ZIP 容器，内容是标准包目录：`package.toml` 位于归档根，或位于唯一的顶层包装文件夹内。文件名必须唯一且不能大小写碰撞。不要手工修改示例压缩包；改完 `docs/examples/*-plugin/` 后运行：

```powershell
python scripts/assets/package-example-plugins.py
```

导出可携带完整依赖闭包，依赖放在 `dependencies/<包ID>/`；`resources` 和依赖引用的授权文件会随包保留。包自身可以放在用户目录中直接导入，也可以压成 `.ntpkg` 分发。

### TypeScript 声明与类型擦除

编辑器类型提示引用 [`packages/nanatype-vue/nanatype-vue.d.ts`](../packages/nanatype-vue/nanatype-vue.d.ts)。导出的 `.vue` 必须是可审查、可读的纯 JS `<script setup>`：

```powershell
cargo test -p nanatype-template -p nanatype-skin
```

主程序运行时故意拒绝未转译的 `lang="ts"`，也不会自动把其他 ES 模块导入解析进 QuickJS。面向普通作者的最简路径是直接写纯 JS；使用 Rust 导出库的作者可在导出前调用 `PackageProject::strip_typescript()` / `export()`。

### 本地检查

无需安装 Node.js 或 Lua。校验一个目录或归档：

```powershell
cargo run -p nanatype-skin --example check_package -- docs/examples/counter-plugin
cargo run -p nanatype-skin --example check_package -- docs/examples/phrase-plugin.ntpkg
cargo test -p nanatype-template -p nanatype-skin
cargo test -p nanatype-plugins
```

排查顺序建议：

1. 先看 `package.toml` 的严格键、能力与文件是否一致，再看路径和依赖。
2. 检查每个 SFC 的块、标签、指令、参数与小于 512 KiB/128 节点预算。
3. 若导入提示 `runtime script statements are not allowed`，要么删除运行时语句保持声明式，要么声明 `["template", "script"]`。
4. 若界面或数据不更新，确认事件在顶层订阅、`useData` 引用已在 `[script].reads` 中声明、`drawCanvas` 与 `NanaCanvas` 的 ID 一致，且状态是允许导出的值类型。

## 7. 安全、同意与签名

- **先审查再运行**：只有包含 `script` 的包需要执行同意；纯皮肤、纯模板、资源与 Shader 包在导入、选择和预览时不会启动脚本。首次启用显示作者、日期、许可证、授权对象、脚本入口、命令、状态绑定、可读取数据及其来源/许可/大小、包位置、签名状态与内容指纹；用户自行确认来源可信后才启动。
- **进程内 QuickJS-NG 沙箱**：应用以 Wasmtime AOT 预编译固定的 `crates/plugins/runtime/quickjs-ng.wasm`。每个插件是独立的 `Store` 和线性内存（默认 8 MiB，可在 `[script].memory_mb` 声明 2–16 MiB），共享一个后台调度线程和 2 ms 休眠 Epoch 看门狗，空闲时不占 CPU。解释器只导入只读的 `nanatype::host_data_query`，没有可用的 WASI 文件、网络、时钟、进程或环境权限。
- **执行限额**：默认单事件 100,000,000 fuel，初始化 500,000,000 fuel；单事件截止约 50 ms，初始化约 200 ms；每插件事件队列 32 条；连续 3 次超时、fuel 耗尽、OOM 或运行时 trap 会熔断并只卸载该包，Trap/超时立即丢弃受损 VM 内存。详见[插件性能、预算与隔离](plugin-performance.md)。
- **能力限制**：脚本拿不到网络、文件系统、外部程序、剪贴板、账户、凭据或持久化存储；也不能加载本机模块、字节码或宿主内存。它只能处理已订阅的宿主事件、读取已声明的数据值，并通过受限模板/Canvas/命令输出结果。
- **完整性封签**：可选的 `package.integrity.json` 用 Ed25519 签名覆盖保护策略、文件清单和受保护文件的 BLAKE3 摘要，`package.toml` 必须受保护。签名只证明内容与公钥匹配，不证明作者现实身份，也不是加密或 DRM；私钥只存系统受保护存储（macOS 钥匙串、Windows DPAPI）。
- **内容变更即失效**：同意绑定包与依赖闭包的 BLAKE3 指纹，并受同意策略版本约束（当前为 2，增加声明数据读取）。内容、依赖、保护策略或范围变化会使旧同意失效；禁用撤销同意，运行中改动包或依赖会停止脚本并要求重新确认。

要查看完整运行模型与验收记录，请继续阅读[统一包整体设计](package-design.md)、[插件性能、预算与隔离](plugin-performance.md)与[皮肤格式](skins.md)。

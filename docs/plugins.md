[简体中文](plugins.md) · [English](en/plugins.md) · [日本語](ja/plugins.md)

# 插件与统一包

这份说明面向皮肤作者、模板作者与脚本插件作者，提供 Vue 3 SFC 插件 API、打包方式和安全限制参考。

## 入门

### 包的组成

包的身份来自 `package.toml`，皮肤样式来自 `skin.toml`，模板与脚本来自 `templates/*.vue`。`capabilities` 可以组合：

- `skin`：皮肤与 DesignSystem / Skin Kit v1 组件样式；
- `template`：纯声明式 Vue 3 SFC 模板（`templates/*.vue`，零 Wasm 开销）；
- `script`：带 `<script setup>` 运行时脚本逻辑的 Vue SFC 插件；
- `resources`：图片、字体和声明式数据；
- `sounds`：音效包。

当前格式为 `format = 1`、`schema = 5`（不接受非 5 版本）。依赖使用精确三段版本，资源使用本包相对路径或 `pkg:<包ID>/<路径>`。依赖缺失、冲突、循环和越界路径会拒绝加载。

### 最小脚本插件包

```toml
format = 1
schema = 5
id = "example.counter"
version = "1.0.0"
capabilities = ["template", "script"]
```

在 `templates/counter.vue` 中编写单文件组件（开发期支持 `<script setup lang="ts">` 与 `@nanatype/vue` 类型定义，导出 `.ntpkg` 时会自动剥离 TypeScript 类型为纯 JS `<script setup>`）：

```vue
<script setup>
defineMeta({
  name: { "zh-CN": "台词计数器", "en-US": "Line counter" },
  default_size: [280, 140],
});

const state = reactive({
  count: 0,
  label: "Lines played: 0",
});

function redraw() {
  drawCanvas("meter", 240, 24, (ctx) => {
    ctx.roundRect(0, 0, 240, 24, 8, [225, 230, 235, 255]);
    ctx.roundRect(0, 0, Math.min(state.count, 20) * 12, 24, 8, [60, 150, 210, 255]);
  });
}

onEvent("line_start", () => {
  state.count += 1;
  state.label = "Lines played: " + state.count;
  redraw();
});

defineCommand("reset", () => {
  state.count = 0;
  state.label = "Lines played: 0";
  redraw();
}, "Reset counter");

redraw();
</script>

<template>
  <NanaPanel id="counter" class="counter-panel">
    <Col gap="8" align="start">
      <Text id="label" role="body">{{ state.label }}</Text>
      <NanaCanvas id="meter" width="240" height="24" />
      <NanaBadge id="reset-button" variant="accent" @click="reset">Reset</NanaBadge>
    </Col>
  </NanaPanel>
</template>

<style scoped>
.counter-panel {
  width: fill;
  height: fill;
  padding: 12px;
}
</style>
```

完整示例位于 `docs/examples/counter-plugin/` 和 `docs/examples/phrase-plugin/`；打包示例可在 NanaType 的“插件与资源包”中导入。

## 操作

### 制作、TypeScript 剥离、安装与签名

1. 在工作目录准备 `package.toml`、资源、`skin.toml` 或 `templates/*.vue`。
2. 编辑器类型提示可引用 `packages/nanatype-vue/nanatype-vue.d.ts`（`@nanatype/vue`）。
3. 使用开启 `--features ts-export` 的 `nanatype-theme`（如 `PackageProject::export`）导出为 `.ntpkg` 时，可通过可选的 `oxc` 管线将 `<script setup lang="ts">` 剥离为干净可读的纯 JS `<script setup>`；主程序构建默认不启用 `ts-export`，运行时加载器会拒绝未经剥离的 `lang="ts"` 文件。
4. 在 NanaType 的“设置 › 插件与资源包”中导入；第一次启用 `script` 插件时审查来源、权限、数据读取和签名状态，再明确同意。

导出会把依赖放到 `dependencies/<包ID>/` 并携带授权信息。

### 声明式数据

在 `package.toml` 中声明数据，并在 `[script].reads` 列出插件需要读取的 ID：

```toml
capabilities = ["resources", "template", "script"]

[script]
reads = ["phrases"]

[data.phrases]
path = "data/phrases.json"
format = "json"
format_version = 1
source = "作者自制"
license = "MIT"
constraints = { type = "object", required = ["phrases"], max_depth = 3 }
```

支持 `text`、`json` 和 `nthz`。格式按声明判断，不按扩展名猜测；导入时会校验字节大小、结构、深度、项目数、字符串长度和数值范围。

## API 参考

### `<script setup>` 静态宏与运行时 API

- 静态编译期宏（仅使用静态宏的组件可只声明 `capabilities = ["template"]`，无需启动 Wasm）：
  - `defineMeta({ name, description, overrides, default_size, overscan, supports_vertical })`
  - `defineParams(...)`、`definePresets(...)`、`defineParamGroups(...)`
- 运行时响应式与生命周期（`capabilities = ["template", "script"]`）：
  - `reactive(initial)` / `computed(getter)` / `exportBinding(key, getter)`：细粒度驱动模板中的 `state.<key>` 绑定（列表按结构比较而非引用比较，确保顺序或元素变化时准确触发更新）；其他包模板还可通过 `plugin.<pkg>.<key>`（如 `plugin.example.counter.count` 或 `v-for="item in plugin.<pkg>.<list>"`，按最后一个 `.` 拆分 `<pkg>` 与 `<key>`）以只读方式订阅已启用脚本插件导出的绑定；
  - `onEvent(type, handler)`：按事件位掩码订阅（未订阅的宿主事件不会进入脚本引擎）；支持 `init`、`line_start`、`line_end`、`speaking`、`expression`、`portrait`、`shake`、`vts`、`chat_message`、`danmaku`、`superchat`、`gift`、`media_update`、`lyric_line`、`param_change`、`command`、`tick`；
  - `onTick(handler, [intervalMs])`：宿主限频为 1 Hz 定时回调（接收 `{ nowMs, dtMs }`，禁用 `requestAnimationFrame` 等高频计时器）；
  - `defineCommand(id, handler, [label])`：声明本地命令，供模板 `@click="id"` 或插件面板按钮触发；
  - `useData(id, query?)`：通过能力受限的只读宿主导入 `nanatype::host_data_query` 直接同步按值查询 `[script].reads` 中声明的 `text`/`json`/`nthz` 数据（`info`、`whole`、`lines`、`pointer`、`slice`、`glyph`；每次分发最多 8 次查询、单结果 64 KiB、单次事件预算 120 KiB）；
  - `drawCanvas(canvasId, [width, height,] (ctx) => ...)`：向同名 `<NanaCanvas id="..." />` 写入紧凑二进制绘制指令（`clear`、`rect`、`roundRect`、`circle`、`line`、`polyline`、`text`）。

### 模板组件与宿主数据绑定

- 14 个 Skin Kit v1 组件接口（`[skin.kit].import` 能力门控包含 `nana_frame`、`nana_panel`、`nana_card`、`nana_badge`、`nana_progress`、`nana_divider`、`nana_avatar`、`nana_header`、`nana_list_item`、`nana_alert`、`nana_stat`、`nana_dialogue`、`nana_log`、`nana_canvas`；Schema 5 已拒绝 `skin.toml` 中的 `[components.nana_dialogue]` 与 `[components.nana_log]` 覆盖表，相关渲染请使用 `[dialogue]`、`[history]` 与 `[design_system]`）。
- 布局原语：`Row`、`Col`、`Box`、`Overlay`、`Marquee`、`Spacer`、`Text`、`RichText`、`Image`、`Progress`、`Badge`、`Divider`。
- 宿主数据命名空间：`dialogue.*`、`media.*`、`lyrics.*`、`history.*`、`chat.*`、`clock.*`、`stream.*`、`param.*`、`overlay.*`、`state.*` 与跨包只读 `plugin.<pkg>.<key>`。

## 安全与生命周期

### 两层混装启停与启用前审查（TOCTOU 校验）

- **两层独立控制**：
  - **包资源层**（`skin`、`template`、`resources`、`sounds`）：安装后立即可用，由 `settings.disabled_packages` 控制（「包资源已启用」开关）；关闭后隐藏该包皮肤/模板/资源/音效并停止其脚本，重新开启资源不会静默授予脚本同意。
  - **脚本能力层**（`script`）：独立受用户显式同意门控，由 `settings.enabled_plugins` 与 `settings.plugin_approvals` 控制（「脚本同意 / 运行状态」与审查按钮）。
- **启用前审查与确认期哈希校验**：启用确认页会显示作者、制作日期、许可证、授权对象、脚本能力、可读取数据、包位置、签名状态和内容指纹。点击确认后，宿主在后台仅重新计算包文件与依赖闭包的 BLAKE3 摘要（不重复编译 SFC）以防范审查期间篡改（TOCTOU）；若摘要变化，立即拒绝启用并提示重新审查。

同意绑定完整包及依赖内容。内容、依赖或策略版本变化后必须重新审查；禁用会撤销同意。运行中的包被修改时，宿主会停止插件并要求重新确认。

### 沙箱与禁止能力

`script` 插件在进程内 **Wasmtime + QuickJS-NG** 沙箱中运行（独立 `.wasm` 实例，所有 WASI OS 存根为零权限，仅保留 1 个只读 `nanatype::host_data_query` 导入，禁用 4 GiB 默认虚拟内存预留）。它没有网络、文件系统、外部程序、剪贴板、账户、持久化存储或宿主内存访问能力；也不能加载本机模块或绕过执行预算。

默认每个包限制为 **8 MiB** 线性内存（可在 `[script].memory_mb` 声明 2–16 MiB），配合 fuel 与 2 ms 周期的 epoch 看门狗，以及单包熔断器（连续超时、Trap 或 OOM 只卸载该包实例，不影响宿主渲染；Trap/Timeout 会立即丢弃受损 VM 内存）。

### 签名

可选的 `package.integrity.json` 使用 Ed25519 签名覆盖保护策略、文件清单和受保护文件的 BLAKE3 摘要；`package.toml` 必须受保护。签名只证明内容与公钥匹配，不证明作者身份，也不是加密或 DRM。私钥由签名工具保存在系统安全存储中。

## 验证

不需要用户安装 Node.js 或 Wasmtime。修改示例后可运行：

```bash
python scripts/assets/package-example-plugins.py
cargo test -p nanatype-plugins
cargo test -p nanatype-theme
```

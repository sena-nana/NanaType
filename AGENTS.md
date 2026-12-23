# NanaType 开发约定

本文件供在本仓库工作的编码代理使用。先读当前源码和测试，再改实现或文档；不要把历史格式或旧 Lua 插件流程重新写回来。面向创作者的完整说明是 [docs/plugins.md](docs/plugins.md)，AI 制作插件包的流程是 [.agents/skills/nanatype-plugin-authoring/SKILL.md](.agents/skills/nanatype-plugin-authoring/SKILL.md)。皮肤着色器与配套样式的写法见 [.agents/skills/nanatype-skin-shader/SKILL.md](.agents/skills/nanatype-skin-shader/SKILL.md)。

## 先定位权威来源

| 主题 | 以这些文件为准 |
| --- | --- |
| `package.toml`、能力、依赖、端口清单 | `crates/pkg/src/package.rs` |
| 包快照、导出、Ed25519 封签 | `crates/pkg/src/project.rs`、`crates/skin/src/registry.rs` |
| 数据声明、格式约束和查询 | `crates/pkg/src/data.rs` |
| Vue SFC 解析与脚本策略 | `crates/template/src/vue_sfc/` |
| 模板 IR、组件、绑定、参数与校验 | `crates/template/src/template/`、`crates/template/src/template_params.rs` |
| Skin Kit v1 的 12 个组件及皮肤兼容 | `crates/template/src/skin_kit.rs`、`app/src/ui/scene/kit.rs` |
| 内置模板示例 | `crates/template/templates/*.vue` |
| 内置皮肤 | `crates/skin/builtin/` |
| `@nanatype/vue` 公共类型 | `packages/nanatype-vue/nanatype-vue.d.ts` |
| 脚本 API、事件、Canvas、日志 | `crates/plugins/runtime/__nanatype_prelude.js` |
| 运行时限、消息编码、事件与绑定校验 | `crates/plugins/src/protocol.rs`、`crates/plugins/src/runtime.rs` |
| 调度、事件掩码、1 Hz tick、熔断 | `crates/plugins/src/scheduler.rs` |
| 应用侧脚本启动、同意、状态注入 | `app/src/plugins.rs`、`app/src/plugins/`、`app/src/ui/plugins.rs` |
| 统一包与性能记录 | `docs/package-design.md`、`docs/plugin-performance.md` |
| 可导入示例 | `docs/examples/counter-plugin/`、`docs/examples/phrase-plugin/` |

## 当前格式与运行模型

- 当前包格式是 `format = 1`、`schema = 4`。`capabilities` 可取 `skin`、`template`、`script`、`resources`、`sounds`，声明必须与包内实际文件一致。
- 皮肤和模板共用统一 `.ntpkg`。模板文件位于 `templates/*.vue`，模板 ID 是文件主名；一个包最多 16 个模板。
- 纯声明式模板只允许顶层静态字面量宏 `defineMeta`、`defineParams`、`definePresets`、`defineParamGroups`，使用 `capabilities = ["template"]`，不启动 Wasm。
- 只要 `<script setup>` 含有其他语句或运行时 API，就必须声明 `script`，脚本以 `capabilities = ["template", "script"]` 为例。分发包需使用纯 JS `<script setup>`；运行时加载器拒绝未转译的 `lang="ts"`。
- 脚本运行在进程内 Wasmtime + 固定 QuickJS-NG Wasm 中。不是 Lua，不是独立 worker 进程，也不是每插件一线程。所有实例共用一个后台调度线程，各自持有独立 `Store` 和线性内存上限；固定解释器只导入只读 `nanatype::host_data_query`。
- 脚本没有文件、网络、外部程序、剪贴板、账户、凭据或持久化存储接口。模板数据通过宿主快照按值提供；声明数据只经 `useData` 查询 `[script].reads`。
- 所有 `--script` 包都要经过逐包审查和内容指纹同意。包、依赖、策略版本或内容变化会撤销/要求重新确认；运行中改动会卸载该包。签名只证明公钥与内容匹配，不是作者身份认证、加密或 DRM。

## Vue 模板实际边界

`packages/nanatype-vue/nanatype-vue.d.ts` 与 `crates/template/src/vue_sfc/template.rs` 必须一致。当前运行时模板支持：

- 12 个 Skin Kit v1 组件：`NanaFrame`、`NanaPanel`、`NanaCard`、`NanaBadge`、`NanaProgress`、`NanaDivider`、`NanaAvatar`、`NanaHeader`、`NanaListItem`、`NanaAlert`、`NanaStat`、`NanaCanvas`（以及内置声明式原语 `DisplayTrack`、`RichTextReveal`、`LogFeed`）。
- 布局与内容原语：`Row`、`Col`/`Column`、`Box`、`Marquee`、`Spacer`、`Text`、`RichText`、`Image`（`img`），以及对应的小写/短横线标签。
- 指令仅 `v-if`、`v-else-if`、`v-else`、`v-for`、`:prop` / `v-bind:prop`、`@click` / `v-on:click`。插值和条件只接受绑定路径、字面比较与布尔组合，不接受任意 JavaScript 表达式。
- 样式只支持单类选择器 `<style scoped>` 和受限布局属性；背景、边框、阴影等表面由当前皮肤的 Design System / Skin Kit 所有。

不要在文档或类型里恢复已被编译器移除的 `DialogueFrame`、`LogFrame` 系列部件、`Decor`、`Shader`、`Component`，或独立 `Overlay`、`Progress`、`Badge`、`Divider` 别名。需要这些外观时使用对应的 `Nana*` 组件。

## 编写与验证

- 改插件 API 或模板能力时，同步检查 `__nanatype_prelude.js`、`protocol.rs`、`runtime.rs`、`nanatype-vue.d.ts` 和 `docs/plugins.md`；行为若涉及同意或性能，再核对 `app/src/plugins.rs` 与 `docs/plugin-performance.md`。
- 改 `docs/plugins.md` 时同步更新 `docs/en/plugins.md` 与 `docs/ja/plugins.md`。三份文档必须保持能力名称、限额、路径和禁止事项一致。
- 示例包源码改动后运行 `python scripts/assets/package-example-plugins.py`，不要只改 `.ntpkg` 压缩包。
- 保留仓库原有编码风格；编辑前先看工作区状态，不要覆盖或回滚他人的未提交改动。

常用检查：

```powershell
cargo run -p nanatype-skin --example check_package -- docs/examples/counter-plugin
cargo run -p nanatype-skin --example check_package -- docs/examples/phrase-plugin
cargo test -p nanatype-template -p nanatype-skin
cargo test -p nanatype-plugins
```

文档、类型声明或模板清单修改后，还要人工比对三语页面与 `nanatype-vue.d.ts`，避免出现“文档有、编译器没有”的组件或 API。

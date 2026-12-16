# 统一包整体设计（项目记录）

总任务：[NanaType #4](https://github.com/sena-nana/NanaType/issues/4)；分阶段验收见[分阶段计划](package-roadmap.md)。本文是当前 NanaType 1.0 统一 `.ntpkg` 包、Skin Kit v1 与 Vue SFC 脚本架构的目标格式与安全边界。

## 结论与边界

- 统一格式是目录或 `.ntpkg`，以严格解析的 `package.toml` 作为身份、能力和权限清单；皮肤、纯声明式 Vue 模板、声明式数据、音效与受控 JS 脚本可混装。
- 包内容以明文、可审查为原则。签名和选择性只读保护用于完整性与编辑边界，不是加密、不可绕过的 DRM，也不能证明现实作者身份。
- 导入、选择皮肤、加载纯 `["template"]` 模板和执行宿主处理管线都不运行任何 JS 脚本。`["script"]` 只有在用户逐插件确认可信来源后才在进程内 QuickJS-NG Wasmtime 沙盒中启动；同意绑定包及依赖闭包的完整内容指纹。
- 脚本没有通用网络、文件、外部程序或宿主对象接口，只能通过受控快照 / 数据查询接口按值读取明确声明的数据。

## `package.toml` 摘要

严格解析会拒绝未知键。当前 `format = 1`、`schema = 6`（不接受非 6 版本）。必备身份字段为小写包 `id`（≤64 字符）、精确三段 `version`、`min_app`、`capabilities`；展示和授权字段包括 `name`、`description`、`tags`、`preview`、`author`、`license`、`created_at`、`licensed_to`。能力必须与内容一致：`skin` 对应 `skin.toml`（零 `.vue`），`template` 对应纯 JS `templates/*.vue`，`script` 对应含运行时逻辑的 `.vue` 与 `[script]` 声明，`sounds` 对应 `sounds.toml`，`resources` 对应额外资源或 `[data]`。

```toml
format = 1
schema = 6
id = "example.dictionary"
version = "1.0.0"
capabilities = ["resources", "template", "script"]
author = "示例作者"
license = "MIT"

[dependencies]
"example.words" = "1.2.0"

[script]
reads = ["phrases", "pkg:example.words/common"]
memory_mb = 8

[data.phrases]
path = "data/phrases.json"
format = "json"
format_version = 1
source = "作者自制"
license = "MIT"
constraints = { type = "object", required = ["items"], max_depth = 8 }
```

## 命名空间、Skin Kit v1 与管线

- **三层正交解耦**：皮肤（`capabilities = ["skin"]`）只含 `skin.toml` 与 WGSL/贴图/字体（Schema 6 支持 `[design_system.surfaces.*].inherits` 与 `[dialogue.box]`/`[history.panel]`/`[history.bubble]` 表面对齐，并在 `[skin.kit].import` 与 `[components.*]` 中拒绝 `nana_dialogue`/`nana_log`）；宿主提供 **Skin Kit v1** 12 个标准组件接口（皮肤通过 `[skin.kit]` 显式选择性 `import` 与 `[components.*]` 外观表定制，未声明组件在预检阶段严格报错拦截）；模板/脚本（`.vue`）只组合标准组件、宿主命名空间与跨包只读脚本绑定 `plugin.<pkg>.<key>`。
- 开发时作者可使用标准 `<script setup lang="ts">` 与 `@nanatype/vue`（`.d.ts`），导出工具链启用 `crates/theme` 的可选 `ts-export` 特性（`oxc`）擦除类型，确保 `.ntpkg` 永远只存人类可读的纯 JS `.vue`（运行时编译器拒绝未转译的 `lang="ts"`）。
- 包内资源用相对路径，跨包资源用 `pkg:<包ID>/<路径>`，内置字体用 `builtin:fonts/...`。依赖必须精确声明且无缺失、冲突、循环或越界；导出将依赖放进 `dependencies/<包ID>/`。继承资源保留父包命名空间，子包不能遮蔽父资源。
- `[data.<id>]` 支持 `text` v1（4 MiB）、`json` v1（8 MiB）和 `nthz` v1（32 MiB）。读取前检查路径、原始字节、解压量、嵌套、项目、字符串、数值和偏移预算；导入完整校验并按内容哈希缓存，解析不进入每帧路径。脚本可通过 `useData(id, query?)` 经由能力受限的只读 Wasm 导入 `nanatype::host_data_query` 直接同步按值查询 `[script].reads`（每次分发最多 8 次查询、单结果 64 KiB、单次事件预算 120 KiB）。
- `[pipelines.<name>]` 只能引用已注册处理器和版本，组成无环图；参数是处理器声明的有限数值，Shader 通过 `textures`/`uniforms` 接收输出。`text.stroke_time_map@1` 输出笔顺时间纹理和 `vec4` 尺寸；纹理边长≤2048，材质纹理预算 32 MiB。结果按数据、材质和排版指纹缓存，进度由 GPU 采样，避免逐帧重建。

## 完整性与同意

可选 `package.integrity.json` 用 Ed25519 覆盖保护策略、文件清单和摘要，`package.toml` 必须受保护；启用指纹是包及依赖闭包的 BLAKE3。混装包采用两层控制：非脚本资源由 `disabled_packages` 开关，脚本能力独立受 `enabled_plugins` + `plugin_approvals` 同意门控，并在确认启用时对文件摘要做轻量 TOCTOU 复检。策略覆盖脚本、`chat`/`media`/`lyrics`/`dialogue` 等事件订阅以及声明数据读取；能力范围或包/依赖变化时会重新核对，运行中修改立即卸载并停止脚本。界面显示来源、签名状态、公钥指纹、模板/脚本清单、每项数据的格式/版本/大小/许可及禁止的系统能力。

## 编辑器与非目标

编辑器使用真实渲染器预览，草稿、撤销和导出都不改当前设置或已安装包；签名私钥只存系统受保护存储（macOS 钥匙串、Windows DPAPI），不进入包或日志。所有脚本在进程内无环境权限 `quickjs-ng.wasm`（仅 1 个只读 `nanatype::host_data_query` 导入、Wasmtime AOT `.cwasm` + 2–16 MiB 线性内存硬上限，默认 8 MiB + 2 ms Epoch 看门狗 + 每包独立熔断器）下执行，编辑即撤销确认。

不提供脚本任意路径、URL、本机模块、网络、高频动画定时器或持久化存储；不按扩展名猜格式，不把签名当作者认证。当前预算与实测数据见[插件性能、预算与隔离](plugin-performance.md)。

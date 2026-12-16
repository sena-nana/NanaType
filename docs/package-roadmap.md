# 统一混装包分阶段计划（项目记录）

总任务是 [NanaType #4](https://github.com/sena-nana/NanaType/issues/4)，格式和安全边界见[统一包整体设计](package-design.md)。每阶段独立交付、独立验收；本页记录当前已完成与验证状态。

## 阶段与验收范围

| 阶段 | 内容重点 | 状态 |
| --- | --- | --- |
| M1 | Vue 3 SFC（`.vue`）编译器、Skin Kit v1（14 组件）、懒订阅/Keyed `each`、17 套内置模板迁移、28 套内置皮肤 Schema 4 升级与遗留 TOML 模板移除 | 已完成并全量验收 |
| M2 | 进程内 0 导入 `quickjs-ng.wasm`（Wasmtime `.cwasm` + 8 MiB/16 MiB 上限 + Epoch 看门狗 + 单后台调度 + 二进制 Canvas + 熔断器）、`@nanatype/vue`、`ts-export` 可选 `oxc` 类型擦除、移除 Lua/Worker 进程与 `PluginNode` | 已完成并全量验收 |

共同格式始终只有一份 `package.toml`、一个 `.ntpkg` 容器和依赖命名空间；皮肤、纯声明式 Vue 模板、资源与受控 JS 脚本正交可组合，仅含皮肤/资源/纯模板/Shader 的包绝不启动脚本引擎。签名验证指定内容与保护策略，但不证明现实作者身份，也不是不可绕过 DRM；同意绑定完整包及依赖闭包。

## 已完成的核心事实

- 严格解析拒绝未知键；能力声明必须和内容一致。全部 28 套内置皮肤已升级至 `schema = 4` 并显式声明 `[design_system]` 与 `[skin.kit]`，17 套内置场景模板在 `crates/theme/build.rs` 预编译为 `.vue` 静态 IR；运行时与启动期零旧 TOML 模板解析、零 `lowered_templates` 遮蔽。
- `PackageProject` / `SkinRegistry` 支持有界内容快照、依赖打包、导出、`Ed25519` 封签与可选 `ts-export` 特性擦除 TS 类型，`.ntpkg` 永远保留纯 JS `.vue`；桌面应用提供导入、校验、逐包同意与真实渲染器预览。
- 数据支持 `text`/`json`/`nthz` 声明、读前预算、导入完整校验与内容哈希缓存；脚本仅可读取 `[script].reads` 中的数据。
- 正式应用的审查、同意、导入导出与 QuickJS-NG 调度均运行在后台线程/调度线程，主 UI 线程仅通过微任务合并增量字段信号和紧凑二进制 Canvas 缓冲更新保留态视图树；全部脚本实例共享单一后台调度线程与 2 ms 休眠 Epoch 看门狗（空闲 0% CPU），不再派生子工作进程。

性能的复现命令与最新 release 实测数据见[插件性能、预算与隔离](plugin-performance.md)。

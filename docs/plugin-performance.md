# 插件性能、预算与隔离（项目记录）

对应 [#9](https://github.com/sena-nana/NanaType/issues/9)。数字来自单台设备和固定负载，用来复现退化与比较量级，不是跨平台性能保证；包架构与阶段状态见[路线图](package-roadmap.md)与[包设计](package-design.md)。

自 NanaType 1.0 架构重构起，插件运行时已由“外部 Lua worker 进程 + IPC”切换为**进程内 Wasmtime + QuickJS-NG 沙箱**（零 WASI / 文件 / 网络导出），UI 通过静态预编译的 `.vue` 场景模板 + 二进制帧指令直绘（`NCAN` binary draw stream）和声明式状态绑定驱动；皮肤系统全部升级至 Schema 4（`[design_system]` + 14 组件 Skin Kit v1）。

## 复现

Windows（若需隔离构建缓存，可设置 `$env:CARGO_TARGET_DIR`）：

```powershell
cargo test -p nanatype-plugins --release --test perf -- --nocapture
cargo run -p nanatype-plugins --release --example plugin_perf
cargo test -p nanatype --release --test plugin_render_perf -- --ignored --nocapture
cargo run -p nanatype --release --example skin_load_perf -- target/audit-skin-load-perf.json
cargo run -p nanatype --release --example render_perf -- target/audit-render-perf.json
```

> 说明：`plugin_render_perf` 包含离屏渲染与 GPU 读回耗时，请对照 `changed_frame` 与 `idle_frame` 量级评估主机渲染预算，勿直接将离屏读回毫秒数换算为实际展示帧率。

## 参考结果

2026-12-12（Windows release 优化构建，进程内 QuickJS-NG + Wasmtime + Schema 4 全量 28 套内置皮肤）：

1. **沙箱冷启动与事件吞吐（`plugin_perf`，1000 次事件）：**
   - `startup_ms`: `0.5877 ms`
   - 事件处理延迟：`median = 0.0459 ms`、`p95 = 0.0484 ms`、`max = 0.0771 ms`
   - Wasm 线性内存基准：`1,966,080` bytes（约 `1.88 MiB`）
2. **重型画布与视图直绘（`plugin_render_perf::heavy_plugin_view`，2047 条绘制指令 + 60 个文本节点，含离屏 GPU 读回）：**
   - `host_validate_p50_ms`: `0.0057 ms`（`host_validate_max_ms = 0.0098 ms`）
   - `changed_frame_p50_ms`: `46.4893 ms`、`changed_frame_p95_ms`: `62.1569 ms`
   - `idle_frame_p50_ms`: `11.2077 ms`
3. **28 套 Schema 4 内置皮肤加载（`skin_load_perf`）：**
   - `cold_registry_ms`: `157.77 ms`
   - `load_all`: `median = 0.0010 ms`、`p95 = 0.0071 ms`
   - `warm_picker`: `median = 0.0185 ms`、`p95 = 0.0701 ms`
   - `rescan`: `median = 2.5879 ms`、`p95 = 2.9544 ms`
   - `decoded_texture_bytes`: `27,441,152`（约 `26.17 MiB`）
4. **模板/场景 CPU Flush 渲染基线（`render_perf`，60 次预热 + 120 次采样，不含 GPU 读回）：**
   - `static` / `pacing_only` / `reveal` / `effects` / `reduced` / `decor`: `cpu_flush_median_ms = 0.0010 ms`（`p95 = 0.0010–0.0011 ms`）
   - `history_30`: `cpu_flush_median_ms = 0.0010–0.0015 ms`
   - `history_1000`: `cpu_flush_median_ms = 0.0031–0.0032 ms`

## 运行预算

当前常量定义在 `crates/plugins/src/protocol.rs` 与 `crates/plugins/src/runtime.rs`：

| 项目 | 上限 / 默认值 |
| --- | --- |
| 脚本源码 | `128 KiB` UTF-8（`MAX_SCRIPT_BYTES`） |
| 单条帧/载荷编码 | `256 KiB`（`MAX_MESSAGE_BYTES`） |
| Wasm 线性内存 | 默认 `8 MiB`（`DEFAULT_MEMORY_LIMIT_BYTES`），硬上限 `16 MiB`（`MAX_MEMORY_LIMIT_BYTES`） |
| Wasm Fuel 预算 | 单事件 `100_000_000` fuel（`DEFAULT_FUEL`），初始化 `500_000_000` fuel（`DEFAULT_INIT_FUEL`） |
| Epoch 超时片与熔断 | 单事件 `25` ticks（`DEFAULT_EPOCH_DEADLINE_TICKS`），初始化 `100` ticks，连续失败 `3` 次熔断（`DEFAULT_CIRCUIT_BREAKER_THRESHOLD`） |
| 事件队列与 Tick | 队列 `32` 条（`MAX_QUEUED_EVENTS`），`TICK_INTERVAL_MS = 1000` ms |
| 状态绑定差分 | 每次更新最多 `64` 个键、`32 KiB`（单字符串 `2048` B，列表最多 `64` 项 × `16` 字段） |
| 画布直绘指令 | 每次更新 `2048` 条绘制指令（`MAX_DRAW_COMMANDS`），零拷贝二进制定长帧 `NCAN` 解码 |
| 数据请求与日志 | 每次分发最多 `8` 次同步查询，查询序列化上限 `1024` B，单结果 `64 KiB`、单次分发总计 `120 KiB`、结果最多 `32` 层；日志每次分发 `16` 行 × `512` B，宿主再限为每插件每秒 `10` 行 |

## 隔离结论

- **能力最小化**：QuickJS-NG 编译为纯计算 Wasm 模块并在 Wasmtime 内进程运行，**不挂载 WASI**，不提供文件系统、网络、环境变量、子进程或宿主指针访问；脚本只能处理已订阅的宿主事件、按值查询 `[script].reads` 声明的数据，并通过受限模板 / Canvas / 命令输出结果，同意页展示能力范围、数据读取与依赖闭包指纹。
- **确定性资源界限**：Wasmtime Fuel 与后台 Epoch 计数器共同截断死循环与超限脚本，配合 8–16 MiB Wasm 线性内存上限与按 `EventMask` 过滤订阅，使插件错误只触发单实例熔断，不影响主程序 UI 与渲染线程。
- **许可证随包随行**：QuickJS-NG 许可证文本（`crates/plugins/runtime/QUICKJS-LICENSE`）已纳入 `scripts/package-licenses.ps1` 与 `scripts/macos-licenses.py` 打包审计清单，发布物不再依赖外部 Lua worker、AppContainer 或 Seatbelt。

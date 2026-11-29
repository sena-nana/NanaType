[package-editor.md](package-editor.md) · [ui-rules.md](ui-rules.md) · [package-design.md](package-design.md) · [skins.md](skins.md)

# NanaType Editor 创作者友好 UX 规范

本文档定义 NanaType Editor 面向美术与皮肤创作者（Artist）的完整交互与信息架构规范，作为编辑器的产品设计与界面实现基准。功能边界与安全模型遵循[统一包整体设计](package-design.md)，基础操作说明见 [NanaType Editor](package-editor.md)，界面实现约束遵循 [UI 规则](ui-rules.md)。

---

## 1. 设计目标、用户画像与架构原则

### 1.1 核心目标

将 NanaType Editor 从“围绕 `skin.toml` 与 `package.toml` 组织的技术编辑器”演进为“以视觉画布与语义属性为核心、兼顾开发者全能力”的创作工作台，使美术创作者在不手写 TOML / WGSL 的前提下，即可完成皮肤新建、图层编排、九宫格切图、素材绑定、响应式适配、参数预设制作与签名发布。

### 1.2 目标用户画像

| 画像 | 默认视图模式 | 典型包类型 | 核心诉求与痛点 |
| --- | --- | --- | --- |
| **美术 / 皮肤创作者（默认主画像）** | **创作模式（Artist Mode）** | `skin`、`sounds`、`resources` | 习惯图层树、可视化属性面板、九宫格辅助线与实时画布；不希望被迫理解 TOML 表路径、内联 `{ param = "..." }` 语法、`[l,t,r,b]` 与 `[t,r,b,l]` 数组顺序差异或依赖版本锁。 |
| **插件 / 高级主题开发者** | **开发者模式（Developer Mode）** | `lua`、`mixed` | 需要直接编写 `main.lua`、`skin.toml`、自定义 WGSL 着色器与 `[data.<id>]` / `[pipelines.<name>]`；需要源码双栏、调试抽屉、原始字段增删与诊断行号跳转。 |

### 1.3 四项核心架构原则

1. **TOML / `package.toml` 始终作为单一事实来源（Single Source of Truth）**
   - 所有可视化修改（属性表单、画布拖拽、九宫格切片、父皮肤切换、参数绑定、预设滤镜应用）均直接通过 `toml_edit` 原语写回 `skin.toml`、`sounds.toml` 或 `package.toml` 的内存文档。
   - 写入操作严格执行稀疏覆盖（Sparse Override）：只写入与继承值/默认值有差异的字段，保留作者原有注释、键顺序与未识别的未知字段。
   - 严禁维护独立的“编辑器私有工程文件”（如 `.ntproj`），确保手动修改源码与可视化操作之间无状态分裂。
2. **通过“创作模式 vs 开发者模式”实现渐进式披露（Progressive Disclosure）**
   - 默认视图模式由包能力决定，用户可随时在顶部工具栏一键切换，切换不改写任何文件，并保留当前选区与表单缓冲。
   - **已确认默认规则**：
     - 纯 `skin` / `sounds` / `resources` 包默认以 **创作模式（`创作模式` / Artist Mode）** 打开。
     - 含 `lua` 能力的包（`lua` 与 `mixed`）默认以 **开发者模式（`开发者模式` / Developer Mode）** 打开。
   - 创作模式聚焦高频视觉任务，折叠或隐藏底层配置表与源码文本；开发者模式完整开放源码分栏、原始 TOML 字段、数据管线与 Lua 调试器。
3. **严格遵守 `docs/ui-rules.md` 规范**
   - **键盘可达与完整焦点状态**：所有自定义控件（九宫格辅助线、3×3 锚点网格、画布元素选中、色值/角色切换）必须支持键盘焦点、方向键微调与清晰的悬停/按下/禁用/错误态。
   - **无障碍名称完整**：所有交互控件必须提供可读的 `accessible_name` / `label`，兼容 `editor/tests/accessibility.rs` 的自动化巡检。
   - **文本优先与静态回退**：装饰、动态效果与九宫格不得挤占或遮挡正文；“减少动态”与静态回退预览必须与动态画面保持同一布局；颜色不作为唯一状态信号。
4. **最大程度复用 `nana_ui` 与 `nanatype_frame::ui::kit` 原语**
   - 优先组合 `nana_ui` 既有组件（`Toolbar`、`SplitPane`、`TreeView`、`Select`、`SegmentedControl`、`Switch`、`Checkbox`、`ColorField`、`NumberInput`、`RangeField`、`ScrubField`、`TextInput`、`ActionMenu`、`Popover`、`StatusBar`、`ToastStack`）与 `kit` / `controls` / `param_controls` 封装，保持视觉令牌（间距、圆角、字阶、语义色）与宿主应用一致。

---

## 2. 全局信息架构与动态活动栏

### 2.1 工作区外壳布局

编辑器沿用统一五段式外壳（见 `editor/src/ui/shell.rs`）：

```
+-------------------------------------------------------------------------+
| 顶部工具栏: [包菜单 v] [类型标签] | [创作模式 | 开发者模式] | 撤销/重做 ... 保存 导出 |
+----+----------------+-----------------------------------+---------------+
| 活 | 左面板         | 中央主区                          | 右栏属性检查器|
| 动 | (对象树 /      | (实时画布 / 素材 / 表单 / 源码)   | (语义卡片 /   |
| 栏 |  文件 / 音频)  |                                   |  播放器 / 调试)|
+----+----------------+-----------------------------------+---------------+
| 底部抽屉 (可折叠/拖拽高度): 问题列表 / Lua 调试日志                       |
+-------------------------------------------------------------------------+
| 状态栏: 保存状态 · 校验摘要 · 签名状态 · 来源标记                         |
+-------------------------------------------------------------------------+
```

- **响应式折叠**：当工作区逻辑宽度 `< 1280px`（`shell::COMPACT`）时，左面板自动收起并在需要时以浮层展开；最小窗口尺寸为 `960×600`。
- **列宽记忆**：左面板宽度（默认 `240px`，范围 `180..360`）与右侧检查器宽度（默认 `300px`，范围 `240..440`）跨工作区与跨会话保持。

### 2.2 顶部工具栏模式切换与状态提示

- **视图模式切换器**：位于顶部工具栏左侧（紧邻包类型标签之后），使用双段 `SegmentedControl` 显示 `创作模式` / `开发者模式`（带快捷键提示）。
  - 切换为**创作模式**：收起“设计”工作区的分栏源码面板（若未显式固定），属性检查器切换为语义卡片，活动栏收起纯技术型入口。
  - 切换为**开发者模式**：解锁全部工作区入口，属性检查器底部展示可折叠的“原始字段与源码跳转”区，设计工作区允许开启分栏源码编辑 `skin.toml` / WGSL。
- **未保存与只读提示**：若打开的包带有他方签名（只读）或存在外部磁盘修改冲突，在工具栏下方通过语义警告横幅直接提示“创建衍生副本以编辑”或处理冲突。

### 2.3 动态活动栏（Dynamic Activity Rail）

活动栏（`Mode`）同时受**包能力（`capabilities`）**与**当前视图模式（`ViewMode`）**过滤：

| 工作区 | 图标 / 快捷键 | 可见条件（能力） | 创作模式行为 | 开发者模式行为 |
| --- | --- | --- | --- | --- |
| **设计**（`Design`） | `Mod+1` | 含 `skin` | 默认首选工作区：视觉对象树 + 实时画布 + 语义检查器 | 增加源码分栏开关、完整表树（含 `shaders`/`materials`/`params` 节点） |
| **素材与文件**（`Files`） | `Mod+2` | 全部 | 显示为“素材”视图：侧重图片/字体/音频可视化浏览、导入与预览 | 显示完整目录树、TOML/JSON/WGSL/Lua 源码编辑器与查找替换 |
| **音效**（`Sounds`） | `Mod+3` | 含 `skin` 或 `sounds` | 保持：打字音/对话开始/继续/命名音效可视化绑定与试听 | 保持，并允许从行内跳转到 `sounds.toml` / `skin.toml` 源码 |
| **数据与管线**（`Data`） | `Mod+4` | 含 `resources` 或 `lua` 或 `mixed` | 仅当工程实际声明了 `[data]` / `[pipelines]` 时显示 | 始终可用，支持新增/编辑 `[data.<id>]` 与 `[pipelines.<name>]` |
| **Lua 脚本**（`Lua`） | `Mod+5` | 含 `lua` | 默认不以该页开屏；手动切至开发者模式或点击进入时提示隔离调试说明 | 默认支持源码编辑、`F5` 隔离 Wasm 调试与自定义事件序列 |
| **包信息**（`Package`） | `Mod+6` | 全部 | 分组清晰的基础信息 + 父皮肤选择器 + 封面上传 | 完整元数据字段 + 依赖清单 + 能力开关与最低版本 |
| **发布与导出**（`Signing`） | `Mod+7` | 全部 | 3 段式引导清单（校验 -> 保护与签名 -> 导出 `.ntpkg`） | 完整呈现保护文件勾选、钥匙串/DPAPI 指纹与手动解封/重签 |

> 注：当用户在某种包中切换视图模式导致当前所在工作区不再属于高亮入口时，不强制跳离当前页面；仅当包完全不具备对应能力时才按 `Mode::effective` 回退到 `Files`。

---

## 3. 启动页与两步新建向导

### 3.1 启动页信息分区

启动页（`editor/src/ui/window.rs`）保持清爽的三区卡片布局：

1. **快速开始（左栏，约 `300px`）**：
   - 主按钮：**新建包 / 皮肤**（打开两步新建向导）。
   - 次要入口：**打开工程目录**、**打开 `.ntpkg` 文件**（损坏包亦可打开修复，他方签名包以只读模式打开并引导衍生复制）。
2. **草稿与恢复（主栏上区）**：
   - 自动恢复快照横幅：若存在崩溃或未保存中断的恢复快照（`package-drafts/recovery/`），置顶显示“恢复上次未保存的创作”与“丢弃”。
   - 草稿卡片网格：显示包名、类型徽章（皮肤/音效/资源/Lua/混装）、最后修改时间、来源标签（新建/衍生/目录）与“继续编辑 / 丢弃草稿”操作。
3. **已安装皮肤与包（主栏下区）**：
   - 支持按“内置模板 / 用户已安装”和包类型筛选。
   - 每张卡片提供 **基于此新建（衍生）** 与 **编辑副本** 快捷按钮，直接带着对应基础包进入新建向导或打开安全副本。

### 3.2 两步新建包向导（2-Step New Package Wizard）

#### 第一步：选择类型与起点模板

1. **包类型选择**：
   - `纯皮肤（skin）` — 推荐默认项，适合外观、字体、框体、立绘与动效创作。
   - `音效包（sounds）` — 仅替换打字音、翻页音与命名音效。
   - `资源 / 数据包（resources）` — 提供字体、图片或声明式文本/JSON/NTHZ 数据。
   - `Lua 插件（lua）` / `混装工程（mixed）` — 自动标记将在开发者模式下打开。
2. **新皮肤起点模板（仅当包含 `skin` 能力时显示，已确认决策）**：
   - **空白画布（Blank Canvas）**：使用可见画布模板（`SKIN_BLANK_TEMPLATE`），默认配置清晰的半透明浅/深底色、可见圆角、描边边框与高对比正文色，避免空白起步时出现全透明黑块导致“画面什么都看不见”。
   - **8 套精选内置皮肤模板（`CURATED_SKIN_TEMPLATES`）**：以带缩略预览与中文风格简介的卡片网格展示：
     1. `nanatype.halo`（光环）— 柔光白卡片配天蓝渐变名牌，清爽百搭
     2. `nanatype.bubble`（气泡）— 糖果贴纸气泡、粗描边、错位阴影与爱心贴纸
     3. `nanatype.subtitle`（字幕）— 无框粗描边白字，适合叠在任意画面上
     4. `nanatype.parchment`（羊皮纸）— 犊皮纸双压线框、四角卷草、皮签与宋体
     5. `nanatype.rpg`（RPG 窗口）— 皇家蓝搪瓷窗、三层倒角与独立名牌小窗
     6. `nanatype.livechat`（直播弹幕）— 圆形头像、纯文字姓名与白色消息气泡
     7. `nanatype.sakura`（樱花）— 春雾粉色毛玻璃、出框樱枝与落瓣装饰
     8. `nanatype.vanilla`（香草）— 瑞士编辑版式、暖白纸面与香草荚深棕竖线
   - **派生方式切换（选择任一内置模板后显示）**：
     - **继承基础皮肤（`Inherit`，推荐）**：写入 `skin.toml` 的 `meta.base = "<base_id>"`，并自动在 `package.toml` 写入 `[dependencies]` 的精确版本锁定；画布中只覆盖需要修改的属性，其余继承父皮肤且随父皮肤更新受益。
     - **独立完整复制（`Standalone Copy`）**：复制模板的资源与完整样式文件到新工程，不建立 `base` 与 `[dependencies]` 绑定，适合需要彻底改写结构或离线完全自包含的创作。

#### 第二步：身份信息与自动 ID 生成

- **展示名称**（必填，支持默认本地化写入 `name.zh-CN` / `name.en-US`）
- **作者名**（必填/推荐填写，用于生成包 ID 前缀与许可声明）
- **许可证**（常用预设下拉：`CC0-1.0`、`MIT`、`Apache-2.0`、`CC-BY-4.0`、`All Rights Reserved` 或自定义）
- **包 ID（`id`）**：
  - 根据“作者名 + 展示名称”自动实时生成符合 `valid_id` 规范的小写标识符（仅含小写字母、数字、`.`、`-`、`_`，总长 `≤ 64` 字符，如 `alice.sakura-diary`），避免创作者因不熟悉包命名规则被阻断。
  - 提供“自定义 ID”折叠开关，允许高级用户或开发者手动覆写并实时校验合法性。
- 点击 **创建并开始创作**：生成完整合法的 `PackageProject` 内存工程并打开，按能力自动进入创作模式或开发者模式。

---

## 4. 设计工作区（Design Workspace）

### 4.1 视觉对象树（Visual Object Tree）

左侧面板将 `skin.toml` 的树形结构重组为面向创作者的图层与样式大纲，并与画布选区、源码光标双向同步：

- **创作模式树结构**：
  - **展示窗口（`dialogue`）**
    - 框体与背景（`dialogue.box`）
    - 对话气泡尾巴（`dialogue.tail`）
    - 正文排版（`dialogue.text`）
    - 说话人名牌（`dialogue.nameplate`）
    - 角色立绘（`dialogue.portrait`）
    - 继续提示符（`dialogue.continue`）
    - 打字显现与光效（`dialogue.reveal`）
    - 引用与扫光（`dialogue.reply`、`dialogue.sweep`）
    - **装饰图层（`dialogue.decor`）**：展开列出每一层装饰（带缩略图标、层级徽章 `框上/框下`、名称/索引，支持快捷上下移、复制、删除）
  - **历史记录窗口（`history`）**：面板、标题、头像、气泡、名牌、分隔线、褪色、打赏事件、装饰
  - **全局外观与排版**：主题配色（`chrome`）、字体角色（`fonts`）、`@提及` 徽章（`mention`）、字符特效默认参数（`effects`）
  - **响应式断点（`responsive`）**：横版（`landscape`）、竖版（`portrait`）、单行（`single_line`）及自定义断点规则
- **开发者模式增强**：额外显示 `params`、`param_groups`、`presets`、`param_checks`、`shaders`、`materials`、`pipelines` 等完整表节点，并保留键名后缀（如 `名牌 · nameplate`）便于对照源码。

### 4.2 四类装饰添加菜单（4-Type Decor Add Menu）

在“装饰图层（`dialogue.decor`）”行尾与工具条提供 **`+ 添加装饰`** 下拉菜单，点击后直接插入具备可见默认尺寸与颜色的合法 `DecorSpec` 并立即选中：

| 装饰类型 | 对应结构（`DecorPresetKind`） | 默认初始外观与行为 |
| --- | --- | --- |
| **图片装饰（`Image`）** | `image` + `size` | 弹出资源选择/导入面板；选定图片后按原图比例生成可见尺寸，默认置于右上角或居中，支持直接拖拽与缩放。 |
| **内置纹样（`Motif`）** | `motif`（16 种 `MotifPreset`） | 展开带图标预览的纹样网格（`rose`, `moon`, `leaf`, `jellyfish`, `lantern`, `citrus_slice`, `orbit`, `sparkle`, `blossom`, `petal`, `flourish`, `rays`, `halftone`, `fold`, `circuit`, `paper`），零外部素材即可绘制矢量曲线装饰。 |
| **文字 / 徽章（`Text`）** | `text` + `text_color` + `text_size` + `font` | 插入带默认符号（如 `★` 或短标签）的文本装饰，可配底色框体、圆角与轮廓。 |
| **几何图形（`Shape`）** | 色块 / 圆角条 / 边框 / 多边形 | 插入可见纯色或渐变装饰块，适用于色条、角标、内框线（`inset`）与多边形裁切装饰。 |

- 每项装饰在对象树与检查器顶部均提供 **层级快捷切换**（`框上 Above` / `框下 Below`）与 **显示条件**（`始终 Always` / `仅说话人出现时 Speaker` / `仅展示框 Display`）。

### 4.3 实时画布（Live Canvas）工具条

画布上方工具条集中控制真实渲染器（`nanatype-frame` 私有 `Stage`）的预览环境：

1. **窗口视图切换**：`展示框（Display）` / `历史记录（History）` / `输入框（Input）`。
2. **测试场景预设（Test Scenario Presets）**：一键替换预览台词、说话人、立绘表情与历史模拟流，用于快速验证极端排版与皮肤边界：
   - **标准对话**：常规中文/双语台词 + 说话人名牌。
   - **长文本换行 / 翻页**：多行长段中文与英文混排，测试 `padding`、`overflow`（裁切/滚动/分页）与继续图标避让。
   - **立绘与表情变体**：附带 `[expr=...]` 表情标记，验证 `portrait.variants` 切换与遮挡关系。
   - **引用回复与 `@提及`**：包含 `[at=...]` 胶囊与引用消息头，验证 `reply` 与 `mention` 对比度。
   - **直播弹幕与打赏事件**（历史视图）：模拟主播消息、观众弹幕、付费留言与礼物徽章，验证 `history.event`、`separator`、`recede` 与 `group_speakers`。
   - **自定义文本**：保留当前手动输入的示例句与说话人。
3. **画布背景与 OBS 绿幕切换**：
   - `浅色棋盘` / `深色棋盘`（透明检查）
   - `浅色桌面` / `深色桌面`（日常阅读环境）
   - **`OBS 绿幕（#00FF00）`** 与 **`OBS 蓝幕（#0000FF）`**（专门供直播/视频创作者检查半透明边缘、描边溢色、发光与对比度保护 `contrast_guard`）。
4. **尺寸与动态控制**：
   - 尺寸预设：`横版 800×240`、`竖版 300×600`、`窄窗 240×160`、`皮肤默认尺寸`、`自定义宽高`。
   - 动态开关：`静态预览` / `实时播放（打字显现与动画）` / `减少动态` / `关闭高级效果（GPU 后备对比）`。
   - 画布缩放：`适应窗口` / `50%` / `100%` / `150%` / `200%`。

### 4.4 扩展直接操纵、4px 吸附、锚点可视化与响应式自动匹配

1. **直接操纵（Direct Manipulation）**：
   - 点击画布任意可见部件（`nameplate`、`portrait`、`continue`、`decor.<i>`）同步选中左侧对象树与右侧检查器。
   - **拖拽移动**：实时更新私有预览 `Skin`，松手时合并生成**单条撤销记录（Undo Transaction）**写回对应层；若目标属性已绑定 `{ param = "..." }`，画布拒绝覆写并弹出友好提示，引导解除绑定或调整参数默认值。
   - **缩放与旋转手柄**：对 `decor` 显示 8 向缩放控制点（`Len::Percent` 缩放时保持百分比单位不变，`Len::Px` 保持像素单位）与旋转手柄；对 `dialogue.box` 选中时显示四边 `padding` / `margin` 可视化拖拽手柄，直观调整正文内边距与留白空间。
   - **键盘微调**：选中部件后，方向键 `±1px`、`Shift+方向键` `±8px`、`Esc` 取消正在进行的拖拽。
2. **4px 吸附辅助线（4px Snap Guides）**：
   - 拖拽或调整大小时，以 `4px` 网格及画布/框体的中心线、边缘线为对齐参考（命中阈值约 `4px`），实时绘制高对比辅助对齐线与间距读数。
   - 按住 `Alt` 键可临时禁用吸附，进行任意亚网格自由定位。
3. **锚点可视化（Anchor Visualization）**：
   - 选中带有 `anchor` + `offset` 的部件（`nameplate`、`continue`、`decor`）时，画布在父框体上绘制 3×3 参考锚点（高亮当前激活锚点），并绘制从参考锚点指向元素自身锚点（带 `offset` 矢量标签）的虚线连线。
   - 切换锚点时（无论在画布还是检查器 `AnchorGrid`），若开启 **“保持视觉位置不变”**（默认开启），编辑器通过 `anchor_offset_preserve_position(from, to, offset, box_size, elem_size)` 自动换算新 `offset`，元素在画面上实现零跳变。
4. **自动匹配响应式写入层（Auto-matching Responsive Write Layer）**：
   - 工具条显示“当前写入层”选择器（`基础层 dialogue`、`横版 landscape`、`竖版 portrait`、`规则 1..N`）以及当前预览尺寸实际命中的层叠链路提示（如 `基础层 → 竖版 → 规则 1`）。
   - **自动匹配模式（默认开启）**：当用户切换预览尺寸预设（如切换到 `竖版 300×600` 或拖动窗口触发某个 `responsive.rules` 断点）时，若存在对应的已声明响应式层，写入目标自动跟随切换到最深匹配层（同时支持点击“锁定写入层”手动固定在 `基础层` 或指定断点），防止创作者在竖版预览里拖动位置却误改了横版基础层。

---

## 5. Schema 驱动的语义化属性检查器（Schema-driven Semantic Property Inspector）

### 5.1 覆盖范围与分组呈现

`editor/src/ui/schema.rs` 为以下全部表路径提供字段元数据（中文名称、说明提示、控件类型、单位、数值范围、默认值与数组语义），驱动 `editor/src/ui/properties.rs` 渲染分组语义卡片：

- **全局与字体**：`chrome`、`fonts.{body, name, accent, latin}`、`mention`、`effects`
- **展示框体系**：`dialogue`、`dialogue.box`、`dialogue.tail`、`dialogue.text`、`dialogue.nameplate`、`dialogue.portrait`、`dialogue.continue`、`dialogue.reveal`（含 `entrance`、`exit`、`light`、`scramble`）、`dialogue.decor`、`dialogue.reply`、`dialogue.sweep`
- **历史记录体系**：`history`（含 `avatar`、`bubble_*`、`name_plate`、`panel`、`title`、`event`、`separator`、`recede`、`reply`、`decor`）

### 5.2 12 种语义控件规范

| 序号 | 控件名称 | 适用字段示例 | 交互与视觉规范 |
| --- | --- | --- | --- |
| 1 | `EnumSegmented` | `appearance`、`side`、`layer`、`align`、`border_style`、`avatar.shape`、`history.layout` | 选项 `≤ 4` 且文案简短时使用分段按钮组，直观展示全部选项，点击即写。 |
| 2 | `EnumSelect` | `contour`、`motif`、`overflow`、`entrance.kind`、`history.entrance`、`ease` | 选项较多时使用带预览图标/说明文字的下拉选择器。 |
| 3 | `AnchorGrid` | `nameplate.anchor`、`continue.anchor`、`decor[].anchor` | 3×3 九宫格点选矩阵，内附“保持视觉位置”开关；开启时切换锚点一次性批量提交新 `anchor` 与换算后的 `offset`。 |
| 4 | `ColorOrRole` | `color`、`border_color`、`text_color`、`mention.fill`、`tail.color`、`shadows[].color` | 集成颜色选择器 + 6 个 `ColorRole` 快捷色卡芯片（`box`、`border`、`accent`、`text`、`name`、`name_text`），芯片实时显示当前皮肤解析后的色块预览，支持一键切换绝对色值或语义角色引用。 |
| 5 | `NumberControl` | `size`、`line_height`、`rotate`、`opacity`、`period_s`、`weight`、`base_ms` | 依据 Schema 绑定每字段专属的 `min`/`max`/`step`/单位标签（如 `px`、`deg`、`s`、`ms`、`%`、`em`），提供滑块/拖拽微调 + 精确数字输入（失焦或 Enter 提交）。 |
| 6 | `LenControl` | `decor[].size[0..1]` | 数值输入 + `px` / `%` 单位切换按钮；切换单位时根据当前画布区域尺寸实时换算等值数值，避免尺寸突变。 |
| 7 | `BoxFourControl` | `padding`、`margin`、`radii`、`border_widths`、`inset` | 含**四向联动锁**与清晰的方向图示输入。**必须严格按字段区分底层 TOML 数组映射**：<br>- **`[left, top, right, bottom]`** 顺序：`dialogue.padding`、`history.padding`、`history.panel.padding`。<br>- **`[top, right, bottom, left]`** 顺序：`dialogue.box.margin`、`dialogue.box.border_widths`、`decor[].inset`、`history.margin`、`history.panel.margin`（以及通用 `ShapeSpec.border_widths`）。<br>- **`[top_left, top_right, bottom_right, bottom_left]`** 四角顺序：`radii`、`history.bubble_radii`。 |
| 8 | `Vec2Control` | `dialogue.region`、`offset`、`portrait.size`、`nameplate.padding`、`gradient.center` | 成对 X/Y 或 W/H 紧凑双栏输入（带标签提示，如 `X / Y` 或 `宽 / 高`），支持方向键步进。 |
| 9 | `AssetSlot` | `frame.image`、`portrait.image`、`continue.image`、`decor[].image`、`fonts.*.file` | 展示当前素材缩略图或字体样张 + 包内同类素材下拉 + 内置字体快捷列表（`builtin:fonts/...`）+ **一键导入并绑定**按钮；当字段为九宫格 `frame`（如 `dialogue.box.frame`、`nameplate.frame`、`history.bubble_frame`）时，额外提供 **`编辑九宫格`** 按钮。 |
| 10 | `OptionalSectionCard` | `tail`、`glow`、`gradient`、`stroke`、`shadow`、`reveal.light`、`reveal.scramble`、`history.panel`、`history.event`、`history.separator`、`history.recede` | 可选子表显示为带启用开关的折叠卡片；开启时自动向 TOML 插入可见、可立即预览的默认配置表（而非空表或全透明），关闭时移除该表或恢复继承。 |
| 11 | `RepeatableList` | `shadows`、`gradient.stops`、`portrait.variants`、`responsive.rules` | 列表卡片支持“+ 添加条目”、上移/下移、删除与行内编辑；`gradient.stops` 顶部实时渲染渐变预览条，`portrait.variants` 支持表情键名与图片绑定，`responsive.rules` 显示断点条件摘要（`≤ 宽×高 · 方向`）。 |
| 12 | `ParamBindPopover` | 任意可参数化字段 | 每行尾部提供参数绑定图标；点击弹出气泡支持：1) 一键绑定已有同类型 `[params.<id>]`；2) 基于当前字段值直接新建参数并绑定 `{ param = "<id>" }`；3) 若已绑定，突出显示参数徽章并提供**一键解绑**（还原为当前解析后的字面量默认值，不残留 `{ param = ... }` 表）。 |

### 5.3 继承指示、开发者回退与稳定测试 Key 兼容

- **继承状态清晰可见**：
  - 本地已覆盖字段：左侧显示强调色指示条；行内或悬停时显示“恢复继承 / 重置默认”图标按钮；支持显示父皮肤名称徽章（如 `继承自 nanatype.parchment`）。
  - 继承自父皮肤或默认值的字段：左侧无覆盖条，控件直接展示解析后的生效值，编辑后即刻变为本地覆盖。
- **开发者模式与未知字段兜底**：
  - 在开发者模式下，或遇到未在 Schema 注册的自定义/未知字段时，卡片底部保留可折叠的“原始字段列表 / 添加任意键”与“跳转到源码位置”按钮。
- **稳定测试 Key 保留原则**：
  - 重构检查器视图时，必须完整保留既有自动化测试依赖的节点 Key（详见 `editor/tests/`）：
    - `editor-properties`、`editor-properties-up`、`editor-properties-add`、`editor-section-reveal`
    - `editor-property-row:{file}:{path}`、`editor-property:{file}:{path}`
    - `editor-property-link:{file}:{path}`、`editor-property-inherit:{file}:{path}`
    - `editor-property-parameter:{file}:{path}`、`editor-property-bind:{file}:{path}`

---

## 6. 交互式九宫格编辑器（Interactive Nine-Slice Editor）

针对贴图框体（`dialogue.box.frame`、`dialogue.nameplate.frame`、`history.bubble_frame`），提供所见即所得的交互式九宫格编辑器（模态面板/覆盖工作区）：

1. **触发入口**：检查器 `AssetSlot` 上的 **`编辑九宫格`** 按钮，或在“素材”工作区选中已被引用为 `frame` 的图片时点击“调整九宫格”。
2. **可缩放透明棋盘画布**：
   - 背景为自适应深/浅透明棋盘格，支持缩放倍数切换（`适应`、`100%`、`200%`、`400%` 像素级查看）。
   - 图片上叠加 4 条可拖拽的切片辅助线（上 `top`、右 `right`、下 `bottom`、左 `left`），线旁实时显示像素标尺与 `8px` 指针命中容差热区。
   - **防交叉边界钳制**：拖动任意辅助线时，自动钳制在 `[0, 图像尺寸]` 内，并保证 `left + right <= image_width` 与 `top + bottom <= image_height`，避免切片线交叉导致渲染异常。
3. **键盘无障碍操控**：
   - 支持 `Tab` / `Shift+Tab` 在 4 条辅助线之间循环聚焦，聚焦线高亮并显示方向指示。
   - 支持 `Arrow` 键按 `±1px` 微调、`Shift+Arrow` 按 `±8px` 步进。
4. **双尺寸实时拉伸预览**：
   - 右侧提供两块实时九宫格渲染预览区，直观检验边角变形与拉伸接缝：
     - **宽横幅预览（`320×90`）**：模拟典型对话横框拉伸。
     - **窄方框预览（`140×120`）**：模拟窄屏或小尺寸名牌/气泡压缩表现。
5. **精确数值与属性控制**：
   - 4 向数字输入框（`上 / 右 / 下 / 左`，映射到 `slice = [top, right, bottom, left]`）+ **四边等距锁定**开关。
   - **`Auto 20%` 快捷切片按钮**：一键按图片宽高的 20% 初始化四边切片值，快速起步。
   - 完整暴露 `NineSlice` 附加属性：`scale`（边框绘制倍率）、`repeat`（中心区域平铺/拉伸切换）、`fill`（是否绘制中心区域）、`layout_inset`（是否将切片厚度计入正文内边距）。
6. **撤销原子性**：在画布上拖动辅助线时仅更新本地临时预览；释放鼠标或提交数值时通过单条 `SetDeclaration` 写入 `<target>.slice`，确保一次完整调整只生成一条撤销记录。

---

## 7. 素材库与一键绑定（Assets Library & One-Click Binding）

### 7.1 素材浏览与内置字体

- 在创作模式下，“文件”工作区优化为“素材库”视图，按资源类别聚合展示：
  - **图片**（`.png` / `.jpg` / `.jpeg` / `.webp` / `.gif`）：网格卡片缩略图 + 像素尺寸 + 透明棋盘预览 + 引用位置徽章。
  - **字体**（`.ttf` / `.otf` / `.ttc`）与 **内置字体（`builtin:fonts/...`）**：直接渲染示例文字（中文+英文+数字），无需先写配置文件即可对比字形风格。
  - **音频**（`.ogg` / `.wav` / `.mp3` / `.flac`）：显示时长、采样率、声道数与点击即播的试听控制条（仅在点击试听时初始化音频设备）。
  - **着色器与数据**（`.wgsl` / `.json` / `.txt` / `.csv` / `.nthz`）：在创作模式标注用途与绑定对象；开发者模式点击直达源码。

### 7.2 一键导入并绑定（Import & Bind）与安全重构

- **一键导入并绑定**：从属性检查器 `AssetSlot` 或设计区点击“导入并绑定”，弹出系统文件选择器导入素材，自动执行内容魔数与扩展名一致性校验、路径规范化拷贝到包内目录（如 `assets/`、`fonts/`、`sounds/`），并在同一次操作中直接把路径写入目标字段，无需手动切换工作区抄写相对路径。
- **重命名影响提示**：重命名或移动素材文件时，自动扫描引用清单并同步更新 `skin.toml` / `sounds.toml` / `package.toml` 中已识别的声明路径；对 Lua 与 WGSL 中的字符串路径提示人工核对；若文件受签名保护则阻止修改。

---

## 8. 包信息与三段式发布清单（Package Info & 3-Tier Publish Checklist）

### 8.1 包信息（Package Info）分组表单

将原有的单列密集表单重组为清晰的三个分组区块：

1. **基础展示信息**：多语言名称（`zh-CN` / `en-US` / `ja-JP`）、多语言简介、分类标签（`classic`, `streaming`, `game`, `retro`, `cute`, `elegant`, `minimal` 等快捷芯片）、封面图选择与预览。
2. **继承与依赖（`base` 联动）**：
   - 当包包含 `skin` 能力时，提供“基础皮肤（`base`）”选择器（可搜索已安装皮肤或清空为独立皮肤）。
   - 切换或清空 `base` 时，自动调用同步逻辑更新 `package.toml` 的 `[dependencies]` 精确版本依赖，并自动清理不再被其他路径引用的孤立旧 `base` 依赖项。
3. **版本、作者与能力声明**：`version`、`min_app`、`author`、`license`、`licensed_to` 与能力标签；创作模式默认折叠高阶依赖细节，开发者模式完全展开编辑。

### 8.2 三段式发布清单（3-Tier Publish Checklist）

发布工作区采用自上而下、状态明确的 3 步检查流：

1. **第一关：内容与兼容性校验（Validation）**
   - 展示实时后台校验状态：
     - **错误（阻断导出）**：如缺少入口文件、无效包依赖、非法 TOML 语法、WGSL 超预算、资源路径缺失等。提供“在问题抽屉中查看”及创作者友好修复引导。
     - **警告（不阻断，但提示改进）**：如对比度不足、缺失封面图、未填写许可证或作者信息等。
2. **第二关：防篡改保护与签名（Integrity & Signing）**
   - 显示当前签名状态与本机密钥指纹（私钥仅存放于 macOS 钥匙串或 Windows DPAPI，绝不写入包或日志）。
   - 若本机尚未创建密钥，提供清晰的“一键生成本机签名密钥”与“签名并非加密/DRM”的透明提示。
   - **受保护文件清单**：`package.toml` 强制勾选受保护；其余资产/脚本默认按需勾选（支持“全选 / 仅核心清单”快捷操作）。已签名自签包支持“解封重新编辑”。
3. **第三关：打包导出（Export `.ntpkg`）**
   - 汇总将一起打包的依赖闭包（`dependencies/<包ID>/`）与包体预估体积。
   - 错误清零后高亮 **导出 `.ntpkg`** 主按钮；导出失败绝不覆写目标文件；导出成功后提供“在文件管理器中定位”以及“在 NanaType 的‘设置 › 插件与资源包’中导入生效”的明确提示。

---

## 9. M4：预设着色器 / 材质滤镜库与可视化参数/预设编辑器

### 9.1 预设着色器与材质滤镜库（Preset Shader / Material Filter Library）

为降低创作者使用受限 WGSL 动效与材质（`schema = 3`）的门槛，编辑器内置一组经 `crate::wgsl` 沙箱与复杂度预算预先验证的精选模板（`PRESET_EFFECTS` / `PRESET_MATERIALS`）：

- **着色器特效库（用于 `dialogue.shader_effects` / `decor[].shader`）**：
  - 区分适用目标：`Background`（背景流光/极光/星尘）、`Border`（边框流光/呼吸描边）、`Artwork`（自绘完整画面）。
  - 每张预设卡片展示效果名称、适用场景、静态回退支持标记（`static_fallback`）与活动条件（`always` / `typing` / `waiting`）。
  - 点击 **应用预设**：自动将对应 `.wgsl` 模板写入包内 `effects/<preset_id>.wgsl`（若不存在），在 `skin.toml` 中声明 `[shaders.<id>]` 并挂载到目标位置，同时开放内置的友好滑块（如周期 `period_s`、强度 `intensity`、颜色或参数槽 `params`）供直接调节。
- **材质滤镜库（用于 `dialogue.text.material`、`box.material`、`border_material`、`history.bubble_material`）**：
  - 提供典型文字/表面材质模板（如渐变扫光、纸纹/颗粒叠加、柔光高光、故障微闪等）。
  - 点击 **应用材质**：自动写入 `materials/<preset_id>.wgsl` 并绑定到选定部件的 `material` / `border_material` 字段。
- 开发者仍可在开发者模式下打开生成的 `.wgsl` 文件进行二次手写定制，且继续受 `MAX_SHADER_BYTES`、`MAX_EXPRESSION_DEPTH` 等沙箱限制保护。

### 9.2 可视化参数与预设编辑器（Visual Params & Presets Editor）

允许创作者无需手写 `[params.<id>]`、`[param_groups.<id>]`、`[presets.<id>]` 与 `{ param = "..." }`，即可为自己的皮肤提供给最终用户在 NanaType 中使用的主题开关与配色方案：

1. **参数暴露与管理（Params & Groups）**：
   - 在任意属性检查器行点击 `ParamBindPopover` → **暴露为皮肤参数**，弹出向导预设好类型（`number` / `color` / `bool` / `enum` / `text`）、当前默认值、推荐范围（`min`/`max`/`step`/`unit`）与分组（`param_groups`），确认后自动生成 `[params.<id>]` 并替换该字段为 `{ param = "<id>" }`。
   - 专门的参数面板支持拖拽排序（`order`）、编辑中/英/日三语参数名称与描述、配置透明色开关（`alpha`）与枚举选项（`options`），以及使用与 NanaType 运行时相同的 `param_controls` 实时试调参数。
   - **对比度守卫规则（`param_checks`）**：提供前景色/背景色对比度配对规则编辑器，自动在参数变化时检验可读性。
2. **预设方案快照（Presets）**：
   - 在画布中调好一套参数组合后，点击 **“将当前参数存为预设”**，输入多语言预设名称（如“夜间深蓝 / 樱粉日间”），自动写入 `[presets.<id>]`。
   - 支持点击任意预设卡片在画布上一键切换预览对比，并单独微调预设覆盖的字段。

---

## 10. 创作者友好诊断与测试 / 无障碍兼容

### 10.1 诊断信息双层表达

- **创作模式（自然语言 + 可操作修复）**：
  - 将底层的校验与加载错误转译为“发生了什么 + 影响哪部分 + 怎么解决”：
    - 例如：将缺图或路径错误提示为“立绘图片 `assets/hero.png` 未找到 —— 点击重新选择或导入文件”；
    - 将对比度警告提示为“正文颜色与框体底色对比度偏低（2.1:1），直播叠屏可能看不清 —— 点击调整文字颜色或开启 `contrast_guard`”；
    - 将循环继承或依赖版本不匹配提示为“基础皮肤版本已变化 —— 点击同步依赖版本”。
  - 点击“问题”抽屉中的条目，优先定位到对应的设计工作区对象与属性检查器字段（而非直接把美术用户丢进 TOML 文本里）。
- **开发者模式（精确工程信息）**：
  - 保留完整文件路径、`line:column` 位置跳转、TOML 键路径与 WGSL 编译器原始诊断信息。

### 10.2 测试与无障碍兼容性约束

所有界面改动必须持续满足既有测试与 [UI 规则](ui-rules.md) 验证基线：

1. **自动化稳定 Key 契约**：保留 `package-editor-*`、`editor-properties*`、`editor-property-*`、`editor-layout-target`、`editor-preview-*`、`editor-asset-*` 等全部既定测试 Key，确保 `editor/tests/package_editor.rs` 与 `editor/tests/editor_authoring_ui.rs` 行为不退化。
2. **无障碍名称巡检（`editor/tests/accessibility.rs`）**：所有交互控件（`button`、`switch`、`slider`、`checkbox`、`combobox`、`text-input`、`radio-group`、`tab`、`spin-button`）无论在 `zh-CN` 还是 `en-US` 下均不得出现空 `label`；图标按钮必须带 `with_tooltip` 或 `accessible_name`。
3. **原子撤销契约**：画布拖动、九宫格辅助线拖动、多字段锚点位置保持切换与一键导入绑定，每次完整交互只产生一条撤销/重做记录（`Action::CanvasEdit` / 单次 `SetDeclaration` / `BatchDeclarations`）。
4. **验证基线命令**：
   ```powershell
   cargo test --workspace --all-targets --locked
   cargo run -p nanatype --example snapshots -- target/ui-rules-snapshots zh-CN
   ```

---

## 11. M1–M4 里程碑规划

| 阶段 | 核心目标 | 关键交付内容 | 验收标准 |
| --- | --- | --- | --- |
| **M1：创作基座与起步体验** | 建立创作模式/开发者模式分流与完整起步闭环 | - 顶部工具栏 `ViewMode` 切换及基于能力的默认模式（纯 `skin`/`sounds`/`resources` 默认创作模式；含 `lua` 默认开发者模式）<br>- 两步新建向导：8 套精选皮肤模板（支持继承 + 自动同步 `[dependencies]`，或独立复制）+ 可见空白画布 + 自动合法 ID 生成<br>- 4 类装饰添加菜单（Image / Motif / Text / Shape）及层级/条件切换<br>- `anchor_offset_preserve_position` 零跳变锚点换算原语 | - 从启动页新建皮肤无需手写一行 TOML 即可在画布看到清晰框体并添加 4 类装饰<br>- 继承模式自动保持 `base` 与 `[dependencies]` 同步且 `package.toml` 校验通过 |
| **M2：Schema 语义检查器与九宫格编辑器** | 用语义控件全面替代手写 TOML 属性表单 | - `schema.rs` 覆盖全量皮肤表与 12 种语义控件（含 `ColorOrRole`、`LenControl`、`OptionalSectionCard`、`RepeatableList`、`ParamBindPopover`）<br>- `BoxFourControl` 严格正确映射 `[l,t,r,b]` 与 `[t,r,b,l]`<br>- 交互式九宫格编辑器（可缩放棋盘、4 条拖拽辅助线、8px 容差、键盘微调、双预览、`Auto 20%`、单次 Undo）<br>- 检查器 `AssetSlot` 一键导入并绑定 | - 新建或编辑皮肤时所有常用视觉属性均可直接点击/拖动/取色修改<br>- 既有 `editor/tests/` 稳定 Key 与无障碍测试全部通过 |
| **M3：画布精准辅助、测试场景与发布清单** | 完善所见即所得布局体验与可靠导出 | - 实时画布测试场景预设（长文/立绘/引用/@提及/弹幕打赏）与 OBS 绿幕/蓝幕背景<br>- 扩充直接操纵（box 内外边距、缩放旋转手柄）、4px 吸附辅助线（Alt 禁用）、锚点连线可视化<br>- 预览尺寸自动匹配响应式写入层与锁定开关<br>- 动态活动栏收拢、素材库重构、包信息分组与 3 段式发布清单、创作者友好诊断转译 | - 切换竖版/横版或断点预设时直接拖拽能自动写入对应响应式层<br>- 创作者可独立完成错误排查、本机签名与 `.ntpkg` 导出 |
| **M4：预设滤镜库与可视化参数/预设** | 零代码赋予皮肤高阶动态材质与用户可调参数 | - 内置通过 `crate::wgsl` 沙箱与预算的 WGSL 预设特效/材质库及一键应用<br>- 可视化 `[params]` / `[param_groups]` / `[presets]` / `[param_checks]` 编辑器与一键参数暴露/解绑 | - 无需编写 WGSL 或 TOML 即可为皮肤添加背景流光/文字材质，并导出带有用户可调主题参数和预设方案的皮肤包 |

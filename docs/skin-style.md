# NanaType 统一样式架构

本文记录当前重构的唯一目标模型。旧 Skin Kit v1、`skin.toml` 视觉表、自定义 CSS 解析器和 WGSL 整页 Artwork 都不在新路径中保留。

## 分层边界

| 层 | 负责 | 不负责 |
| --- | --- | --- |
| `nana-ui-css` | CSS 词法与语法、Selectors 4、变量、级联、标准属性和 `StyleOp` | NanaType 的组件/场景语义 |
| `nanatype-style` | Part 契约与匹配、`-nt-*` 扩展属性、资源引用、预算和编译结果 | 重复实现 CSS 引擎 |
| 模板编译器 | 页面结构、绑定、显式公开 part | 皮肤视觉表面 |
| 场景渲染器 | 生成 `PartTree`，应用解析后的样式 | 根据皮肤 ID 写外观分支 |
| `nanatype-wgsl` | 局部 GPU 程序校验、编译、成本和沙箱 | 整页模板构图 |

`nana-ui-css` 是唯一 CSS 前端。NanaUI 的标准属性直接编译为 `nana_ui_core::StyleOp`；NanaType 只在同一套解析结果上注册宿主扩展属性。

在纯 CSS 皮肤中，`nana-*[part]` 规则本身就是“提供该组件”的声明；没有规则的目标组件不会因为契约全局已注册而被误判为兼容。模板导出的 part 在配对时注册并重新绑定已编译规则，契约、能力或安全校验失败会拒绝该皮肤/模板组合。

`@container` 对 Skin Kit 组件使用组件自身的布局盒尺寸，而不是窗口尺寸；未显式给定尺寸的组件使用其布局可用的父级尺寸。模板 part 的 `v-if` 通过外部 `when` 包装控制，隐藏时连同 CSS 容器一起退出布局。

## 包结构

```text
package.toml            包身份、能力、依赖、参数、数据、WGSL 与音效声明
skin.toml               可选，仅包级功能配置，不包含视觉字段
skin.ntcss              唯一视觉来源：令牌、组件、对话、历史、动效绑定
templates/*.vue         场景结构和数据绑定
shaders/*.wgsl          part 局部 Shader / Material
images/ fonts/ sounds/  包内资源
data/                   声明式数据
package.integrity.json  可选完整性封签
```

`.ntcss` 是 NanaType 的受限 CSS 方言，不宣称是标准 `.css`。TOML 只保存包层级的功能配置；颜色、字体、表面、布局、响应式和 WGSL 挂载位置都进入样式文件。

## Part 模型

组件和宿主场景都产出类型化 `PartTree`：

```rust
PartNode {
    contract: ContractId,
    part: PartId,
    states: StateMap,
    attributes: BTreeMap<String, String>,
    children: Vec<PartNode>,
}
```

- Skin Kit 的 12 个组件公开稳定 part。
- `nana-dialogue` 公开 `root`、`box`、`tail`、`nameplate`、`portrait`、`body`、`continue`、`decor` 等 part。
- `nana-history` 公开 `panel`、`search`、`list`、`row`、`bubble`、`name`、`avatar`、`event`、`separator` 等 part。
- 页面模板可通过节点上的 `part` 属性导出模板级 part，并随 `TemplateSpec` 形成版本化契约。

标准 part 的未知引用是加载错误；模板 part 在皮肤与模板配对时验证。缺少可选 part 只给预览警告，显式要求的 part 缺失才拒绝组合。

## 样式语法

标准 CSS 语法、变量和 at-rule 由 `nana-ui-css` 处理：

```css
:root {
  --surface-card: #2a1420;
}

nana-card[data-variant="accent"][part="surface"] {
  background: linear-gradient(180deg, var(--surface-card), #17111a);
  border: 1px solid var(--border);
  border-radius: 3px;
  box-shadow: inset 0 0 0 1px var(--border);
}

nana-dialogue[data-source="display"][part="box"] {
  -nt-frame: nine-slice("images/frame.png", 12px);
  -nt-shader: effect("hologram") overlay;
  -nt-decor: image("images/ornament.png") top-right / 24px;
}
```

`-nt-frame: none` clears an inherited frame in a later conditional rule.
The `nine-slice(...)` form also accepts explicit `fill`/`no-fill`,
`no-repeat`, `layout-inset`/`no-layout-inset`, and `scale(1)` options. The
pinned NanaUI border-image painter stretches every tile and cannot scale only
the source crop, so `repeat` and every non-unit `scale(...)` are rejected with
a source diagnostic instead of being accepted as silent no-ops.

`-nt-material: none` and `-nt-shader: none` clear an inherited material or
shader layer on the selected part. Conditional responsive rules therefore
replace authored values instead of silently retaining the base layer.

Repeated `-nt-decor` or `-nt-shader` declarations within the same winning
declaration block form an ordered list. A later winning rule replaces that
whole property family with its own ordered list (or `none`), so source order
inside one block is preserved without letting earlier rules leak through the
cascade.

组件都是所在模板 `root` 的后代，因此可以只给某一个模板里的组件换外观：

```css
template[data-template="nanatype.clock"] nana-frame[part="surface"] {
  background: transparent;
  -nt-frame: nine-slice("props/gable.webp", 1px, 1px, 1px, 1px) fill scale(1) no-repeat no-layout-inset;
}
template[data-template="nanatype.goal_bar"] nana-progress[part="track"] {
  min-height: 20px;
}
```

`nana-progress[part="track"]` 的 `min-height` 是进度条的最小粗细，会盖过模板写的更小的 `thickness`，用来放下画出来的刻度。

标准属性直接使用 NanaUI CSS 能力。NanaUI e85ee26 的 `parse_stylesheet` 不接受 `::part(...)`，因此 contract v1 使用公开 `part` 属性选择器。NanaType 扩展属性使用 `-nt-` 命名空间：声明先由 NanaUI 解析、归一化并通过 `expand_vars` 展开变量，再交给 `nanatype-style` 的宿主属性解析器生成类型化操作。

| 扩展属性 | 输出 |
| --- | --- |
| `-nt-frame` | 九宫格或框体 |
| `-nt-decor` | 装饰层列表 |
| `-nt-contour` / `-nt-motif` | 轮廓与图形母题 |
| `-nt-material` | 局部材质引用 |
| `-nt-shader` | 局部 Shader 引用与合成层 |
| `-nt-motion` | 受控动效预设 |

自定义解析器只接收 NanaUI 已解析并展开变量的 `ComponentValue`，不接触 CSS 文本。声明顺序、`!important`、特异性、层、媒体/容器条件和错误位置统一使用 `nana-ui-css` 的结果。当前 contract v1 只允许无条件 `:root` 自定义属性；part 级变量留待后续版本。

## WGSL 模型

WGSL 从“整个模板的完整画面”变为 part 局部程序：

- `material`：计算 part 的局部表面像素。
- `fill` / `border`：替换或叠加对应绘制层。
- `overlay`：局部前景效果。
- `mask`：局部遮罩或进度。
- `artwork`：只允许挂在显式声明为自绘的 part 上，不能隐式覆盖整页文本和布局。

样式只引用包配置中声明的名称：

```toml
[shaders.hologram]
source = "shaders/hologram.wgsl"
static_fallback = "images/hologram.png"
```

```css
nana-dialogue[part="box"] {
  -nt-shader: effect("hologram") overlay;
}
```

预算分为三层：

1. 单程序静态上限：源码、IR 节点、调用深度、参数、纹理、binding 和固定 ABI。
2. 单 part 上限：Shader 层数、独占规则、是否允许覆盖文本。
3. 场景/皮肤总预算：按程序成本、活跃实例数、纹理内存和 pass 数汇总；
   `decor(...)` 内部的 shader、material 和 border-material 同样计入，
   超预算回退到 CSS 基础样式或静态 fallback。

## 性能约定

- 样式文本只在包加载、参数变化或热重载时解析。
- 运行时使用已编译规则和 selector 匹配结果，不解析 CSS 文本。
- 规则按 subject component/part 建立索引，动态状态只重算受影响的 part。
- Shader 以编译程序、参数、part 尺寸和输入状态为缓存键；隐藏 part 不调度 Shader。
- 包加载阶段收集全部样式资源引用，进入指纹、导出、继承和完整性校验。

## 迁移原则

- 不保留 v1 兼容分支、`[components.*]` 或旧 `KitComponentStyle` 运行路径。
- 调色板可以省略 `text_on_accent`、`text_muted` 与 `surface_subtle`：宿主从参数代入后的 `accent`、`text`、`surface`、`border` 推导，换预设时文字对比度随之更新。写了就以写的为准。
- Skin Kit 组件的间距、字体角色、行高和文字颜色角色由宿主样式表 `crates/skin/src/kit_base.ntcss` 提供，排在皮肤之前、优先级相同，皮肤写了就以皮肤为准；只作用于皮肤写过样式的组件。皮肤只写配色、轮廓、字重和装饰。
- 组件根的 `padding` 以模板写的为准，模板没写时才用皮肤的；前景装饰需要的让位空间始终保留。
- Skin Kit 各变体（`accent`、`warning` 等）的基准外观由宿主样式表 `crates/skin/src/kit_variants.rs` 提供，皮肤只写与之不同的部分。
- 28 套内置皮肤、内置模板和示例包全部迁移到 `.ntcss` 与新 WGSL 绑定方式。
- 绘制只走 `skin.ntcss`；已迁移的 TOML 视觉表出现即报错，不用适配器保留双路径。宿主推算对比度、事件行配色与窗口排版所需的颜色和尺寸由 `crates/skin/src/look.rs` 从解析后的样式读回，清单里不再有第二份；去向见 [Part 契约 §12](skin-parts.md)。
- 样式表只写与已有规则不同的声明：变体、`@media` 和 `[data-*]` 规则不重复基础规则，条件相同的规则合并为一条。
- 每个阶段都必须通过部件契约、样式编译、资源/预算和渲染回归测试，禁止以皮肤或模板 ID 写补丁分支。

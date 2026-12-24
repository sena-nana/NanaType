---
name: nanatype-skin-shader
description: 为 NanaType 皮肤编写、审查或优化 WGSL 着色器（-nt-shader / -nt-material）与配套 skin.ntcss，制作直播间组件的精细装饰。涉及皮肤 .wgsl、skin.toml 的 [shaders.*] / [materials.*]、部件质感与流光动效、着色器预算或沙箱报错时使用。
---

# NanaType 皮肤着色器

目标是近看有材质、远看有构图，同时几乎不占直播机的 GPU。做法是分工：**CSS 管几何和状态，贴图管具象图案，静态着色器管材质和光，动态着色器只管一小块会动的地方。**

包格式、模板和打包流程见 [nanatype-plugin-authoring](../nanatype-plugin-authoring/SKILL.md)。限额以源码为准：`crates/wgsl/src/lib.rs`（沙箱、接口）、`crates/style/src/budget.rs`（场景预算）、`app/src/ui/shader_effects/`（调度、缓存、熔断）、`docs/skin-parts.md` §8（各部件允许的层）。

## 1. 先选手段

从上往下选，能用前一项就不用后一项。

| 要画的东西 | 手段 | 运行成本 |
| --- | --- | --- |
| 底色、渐变、圆角、描边、内外阴影、辉光 | 标准 CSS | 极低，任意尺寸清晰 |
| 灯笼、卷轴、花枝等具象图案 | `-nt-decor: decor(image(...))`；要拉伸时用 `nine-slice` 或静态着色器分段采样 | 一次采样 |
| 漆面、金属、纸纹、玻璃，随尺寸变化的边框 | 静态着色器：`animated = false` | 每个尺寸画一次，之后复制 |
| 部件或文字自身的纹理 | `-nt-material`（入口是 `fn material`） | 静态，随重绘计费 |
| 流光、呼吸、气泡、波纹 | 动态着色器，单独一层，面积尽量小 | 每帧 = 节点数 × 像素 |

**动静必须拆成两个程序。** 只要有一个像素随时间变，整个程序就得每帧重算。静止的漆面配一道流光，应写成一个 `animated = false` 加一个动态小层，而不是合在一起。

具象图案不要用 SDF 硬堆：画成 PNG 更精细，也更便宜。

## 2. 沙箱约束

通用着色器教程里的这些写法在这里不成立：

| 常见做法 | 这里的情况 | 改用 |
| --- | --- | --- |
| `dpdx` / `dpdy` / `fwidth` | 拒绝加载 | 解析梯度求法线；用逻辑像素距离抗锯齿 |
| `for` / `loop` 写 FBM、光线步进 | 拒绝加载 | 手动展开 2–3 个倍频；不做光线步进 |
| ACES、`pow(col, 0.4545)` | 能编译，但颜色错误 | 直接返回**线性、非预乘** RGBA，宿主负责转换 |
| 读取背后画面做折射或模糊 | 没有接口 | 用 CSS 半透明表面加高光表现玻璃 |
| 自定义 uniform、全局变量、入口 | 拒绝加载 | `params`（8 个浮点数）、`bindings` + `param(i)`；`const` 可用 |
| 跨帧状态、逐帧随机数 | 没有接口 | 只用 `phase` 与固定种子 |

硬上限：IR 节点和展开成本各 4096（函数每调用一次就重新计一次）；调用深度 8；单条语句 256 个运算符；表达式嵌套 64 层；每程序 2 张贴图；每皮肤 16 个着色器定义，解码后贴图共 32 MiB；每部件 4 层；每场景 32 个程序、32 个 pass、64 个部件实例。`fx_`、`nm_`、`__` 开头的名字和 `param`、`sample0` 等函数名归宿主。

名额按 `[shaders.*]` 的条目算，同一个 `.wgsl` 换参数或贴图也另占一个。对话框的响应式版画通常已占 4 个，给组件分配前先数一遍。

## 3. 性能写法

- **先看面积，再看节点。** 工作量 = 展开成本 × 物理像素 × 每秒绘制次数，2× 屏的像素是 4 倍。宿主的每秒预算是防止失控的保险丝，不是设计目标。
- **自定目标**（经验值，不是宿主限制）：静态层不超过约 2500 节点；持续动画层不超过约 400 节点，且只覆盖需要动的部件。
- **静态层声明** `animated = false` 与 `static_fallback = true`。冻结画面按尺寸、缩放和亚像素位置缓存，所以不要给挂着静态着色器的部件做尺寸或位移动画。
- **动态层说明何时会动**：事件触发用 `active = ["line:0.6"]`，步进动画用 `cadence = 2`。条件之外输出不能依赖时间。
- **少采样**：没有 mipmap，大图缩小会闪。让贴图接近实际显示尺寸的 2–3 倍，必要时按 alpha 加权取 4 点（见 `crates/skin/builtin/lantern/props.wgsl` 的 `tap`）。
- **分支**：预算把两侧都计入。按 `params` 选择整块画法时用 `if`，各像素走向一致；逐像素的小差异用 `select`、`mix`、`smoothstep`。`select` 两侧都会求值，不能省掉昂贵计算。
- **数学**：旋转矩阵写成常量；`sin` / `cos` 只对 `phase` 算一次再复用；整数次幂用连乘。

## 4. 质感写法

[examples/plaque.wgsl](examples/plaque.wgsl) 是完整示例（漆面、半圆金边、投影，1218 节点），新材质从它改起。

1. **三层细节来自同一个高度场。** 宏观定明暗，中观用拉长的矩阵做拉丝或纤维，微观给颗粒。每个倍频用自己的 `mat2x2`，振幅逐层明显减小。
2. **法线来自解析梯度。** 噪声函数同时返回值和梯度，经矩阵变换后按链式法则乘回（示例中的 `n.yz * m`）。SDF 的向外方向就是倒角的斜率方向，可以直接并进同一个法线。
3. **一盏固定的灯。** 整套皮肤统一左上光，与 CSS 的 `box-shadow` 方向一致。漫反射定体积，高光只落在金属和倒角，菲涅尔只用来提亮边缘。
4. **暗部偏冷，亮部偏暖。** 用不同通道系数乘主题色，不要整体乘灰。
5. **颜色取自主题。** 用 `i.base`、`i.accent`、`i.border`、`i.text`，换色板时自动跟随。它们只有这四种，着色器读不到其他 CSS 变量，额外的颜色用 `bindings` 传入。
6. **抗锯齿用逻辑像素。** `i.uv * i.size` 就是逻辑像素，边缘用约 1.3px 宽的 `smoothstep`，细线不窄于 1px。
7. **按像素定尺寸。** 边框、纹理颗粒和圆角写像素值，不写 `uv` 比例，否则部件拉伸时会变形。
8. **留白。** 文字区的明暗起伏要小，细节集中在边框和角落。
9. **大面积暗色渐变**加固定的半级噪声去色带；噪声不能随时间变，否则推流编码会浪费码率。

菲涅尔、次表面散射和三层噪声都是手段：小徽章上看不见的就删掉。

## 5. 接入 CSS

层的顺序决定会不会盖住文字：

| 层 | 位置 | 用法 |
| --- | --- | --- |
| `fill` | 内容之下 | 在有底色的部件上叠材质。覆盖范围取自部件自身的填充，透明底色会让它不可见 |
| `overlay` | **内容之上** | 不依赖底色。画不透明图案时，挂在垫在内容后面的空卡片上 |
| `border` | 内容之上 | 只覆盖描边区域 |
| `artwork` | 自绘轮廓 | 只用于 `nana-dialogue[part="decor"]`；组件部件会忽略它 |

着色器不能画到部件外。外发光交给 `box-shadow`，或把垫底卡片放大并在着色器里留边。

```toml
# skin.toml
[shaders.plaque]
source = "plaque.wgsl"
animated = false
static_fallback = true
intensity = 1.0

[shaders.gleam]
source = "gleam.wgsl"
period_s = 16.0
intensity = 0.6
```

```css
/* skin.ntcss：先保证没有着色器也成立，再叠质感 */
nana-card[data-variant="plaque"][part="surface"] {
  background-color: #00000000;
  background-image: none;
  border-width: 0px;
  box-shadow: none;
  /* 与着色器轮廓一致的底层：着色器停用时仍是一块完整的牌子 */
  -nt-decor: decor(layer(below), anchor(top-left), inset(8px 8px 8px 8px), radius(10px), color(var(--surface)), border(var(--border) 2px solid));
  -nt-shader: effect("plaque") overlay;
}

nana-progress[part="fill"] {
  background-image: linear-gradient(180deg, #fbe9b8 0%, #ddb568 45%, #a9773a 100%);
  border-radius: 999px;
  -nt-shader: effect("gleam") fill;
}
```

```vue
<!-- 空卡片垫底，内容是它的后一个兄弟节点 -->
<NanaCard variant="plaque" class="back" />
<Col class="content">…</Col>
<!-- <style scoped>  .back { position: absolute; inset: 0px; } -->
```

- 同一规则块里可写多条 `-nt-shader`，按顺序叠加；后面胜出的规则会整体替换前面的列表。
- 组件里的动画要直接挂在 `surface` 或 `root` 的 `-nt-shader` 上；写在 `decor(shader(...))` 里的不会为组件申请动画帧。
- 组件底板要做斜切、缺角等异形时，把 `background-color` 设为完全透明、`border-width` 设为 0 再挂 `fill`，轮廓由程序的 alpha 决定。挂在 `nana-progress[part="surface"]` 上的程序可读 `i.progress`（0–1）。
- 列表里的每一行都是一个实例，会计入 pass 上限。重复项用 CSS 和贴图，着色器留给外框。
- 绘制顺序是背景 → `layer(below)` 装饰 → `fill` 着色器。不透明的 `fill` 会盖住下层插图：内部只输出与 `i.base` 的差异，或降低 alpha。
- 只改某个组件时加模板前缀：`template[data-template="nanatype.clock"] nana-frame[part="surface"]`。
- 位移、缩放、透明度这类整体运动优先用 `-nt-motion`、`transition` 或 decor 的 `motion(...)`。
- 组件着色器在没有台词时照常绘制；历史记录部件上的着色器也一直绘制；对话框上的只在有台词时绘制，所以它的底层样式要能独立成立。

## 6. 动效

- 循环统一 16 秒，时间项只用 `phase` 的整数倍频率，首尾才能接上。
- 文字区的像素不随时间变化；轮廓的透明度不随时间变化。
- 亮度变化克制，不做全幅闪烁。
- 单程流光从部件外开始、到部件外结束，见 [examples/gleam.wgsl](examples/gleam.wgsl)。
- 减少动态效果时画面会冻结，要保证静止姿态本身好看。

## 7. 验证

```bash
# 语法、沙箱、节点数；有 error 就是没有加载
cargo run -p nanatype-skin --example check_package -- <包目录>
# 渲染 [shaders.artwork]；1× 查细线，2× 查质感，--at 查循环的其他时刻
cargo run -p nanatype --example skin_artwork -- --package <包目录> --out <png> --scale 2 --at 4000
```

`skin_artwork` 只渲染 `artwork` 层，也不解析 `base`。单独打磨组件材质时，建一个没有 `base` 的临时包，把程序命名为 `artwork` 并挂到 `nana-dialogue[part="decor"]`，`region` 设成组件尺寸。

改内置皮肤后再运行：

```bash
cargo test -p nanatype-skin
cargo test -p nanatype --test skin_shaders --test runtime_shader_budget --test skin_rest_frame
cargo test -p nanatype --test scene_visual_review
```

交付前逐项确认：

- [ ] `check_package` 没有 error，节点数在自定目标内
- [ ] 静止部分与动态部分是两个程序，静态的已声明 `animated = false`
- [ ] 看过 1× 和 2× 的真实渲染，以及最窄和最宽两种尺寸
- [ ] 关闭“皮肤高级效果”后，部件仍完整、文字仍清晰
- [ ] 没有盖住文字，文字背后没有强纹理
- [ ] 动态层看过循环首尾和中段，接缝处没有跳变

[简体中文](skins.md) · [English](en/skins.md) · [日本語](ja/skins.md)

# 皮肤格式

皮肤是统一包体系的一种能力。每个目录包以 `package.toml` 声明身份、版本、能力和依赖，以 `skin.toml` 描述样式，并携带图片、着色器、字体、音效及授权文件。压缩分发格式为 `.ntpkg`；旧 `.ntskin` 格式不再支持。设置 › 插件与资源包 可以管理全部包，皮肤页只显示提供皮肤能力的包。

框架默认值是透明无框、系统字体、黑色正文和静态表现，不携带具体皮肤设计。全部 28 套内置皮肤都是独立包；光环只是应用默认选择的普通包。

## 快速开始

1. 创建一个目录，写入 `package.toml` 和 `skin.toml`。
2. 在 `package.toml` 声明 `capabilities = ["skin"]`、版本、作者和许可证。
3. 在 `skin.toml` 设置对话框、历史记录、字体和装饰；图片、字体和音效放在包目录内。
4. 在 NanaType 的“设置 › 插件与资源包”导入目录或 `.ntpkg`，通过皮肤预览检查展示框和历史记录。

想从现有皮肤开始时，可用 `base` 继承并声明精确版本依赖。完整字段说明在下文；包身份和依赖规则见[统一包整体设计](package-design.md)。

## 包身份和共享资源

```toml
# package.toml
format = 1
schema = 6
id = "my.sakura"
version = "1.0.0"
capabilities = ["skin"]          # 可组合 skin、resources、template、script、sounds
name = { zh-CN = "樱", en-US = "Sakura" }
author = "你的名字"
license = "CC-BY-4.0"
base = "nanatype.halo"           # 可选，只继承配置

[dependencies]
"nanatype.halo" = "2.1.0"
"my.shared" = "1.0.0"
```

`package.toml` 严格解析，未知键会拒绝加载；声明的能力须与内容一致：`skin` 对应 `skin.toml`，`template` / `script` 对应 `templates/*.vue`，`resources` 须携带资源文件。`skin.toml` 仅保存样式。包内文件使用相对路径；跨包引用使用 `pkg:my.shared/images/paper.png`。常用字体继续使用 `builtin:fonts/LXGWWenKai-Regular.ttf`。只有声明的依赖闭包可见；缺失、版本不符、冲突、循环和路径越界均会拒绝加载。继承来的相对资源保留父包所属命名空间，避免被子包同名文件覆盖。

导出会携带完整依赖和授权文件，依赖保存在 `dependencies/<包ID>/` 下；同一依赖闭包内每个 ID 固定一个精确版本。引用其他包的资源不会执行该包的脚本。详情见[功能插件接口](plugins.md)。

通用界面采用独立的 NanaUI 中性配色，在设置 › 常规 › 界面外观中选择跟随系统、浅色或深色。只有展示框、历史记录框和输入编辑区域随皮肤变化；皮肤选择器中的缩略图、示例及色板也保留皮肤效果。输入窗工具栏、状态栏和弹幕面板均使用通用配色。`chrome` 提供内容强调色、行内标签底色和文字对比色，不改变应用界面。

## 内置皮肤

下表每一项均为独立皮肤包，其目录为 `crates/skin/builtin/<ID 去掉 nanatype. 前缀>/`；包清单、样式和素材随包分发。

内置皮肤不编译进可执行文件，而是以文件夹形式随安装包分发：Windows／Linux 在 `runtime/resources/skins/`，macOS 在 `NanaType.app/Contents/Resources/skins/`，改动一套皮肤只更新它自己的文件；它们引用的字体在同级的 `fonts/`（见 [fonts.md](fonts.md)）。打包脚本从 `crates/skin/builtin` 复制，去掉 SVG 源文件和点文件。开发构建（`cargo run`、测试）直接读取源码树里的 `crates/skin/builtin`；环境变量 `NANATYPE_BUILTIN_SKINS` 可指定其他目录。该文件夹只读：程序启动时读取一次，不监视改动，也不在其中安装或删除；自己的皮肤放在用户皮肤文件夹。默认皮肤「光环」在可执行文件里另有一份，无法删除：删掉它的文件夹或整个 `skins/` 后程序仍能启动，光环照常可用；其他内置皮肤的文件夹被删掉后只是不再出现在皮肤库里，重新安装即可恢复。

设置 › 外观与播放 › 皮肤 › 预览同时画出展示框和历史记录，右侧调整整套皮肤共用的参数、预设和强调色。每个组件自己的外观在设置 › 外观与播放 › 组件里点进该组件后调整：页面顶部是这个组件在它所用皮肤下的示例，下面可以调正文字体（下拉选择）、字号（数字框）、行高（拖动条）和文字颜色（取色器）；展示框还有名牌颜色、展示框颜色、超出展示框时的处理、满页自动翻页、姓名框和文本框装饰的缩放。这些都按皮肤保存：同一个组件换到另一套皮肤时，用的是那套皮肤里的设置。改动先显示在预览里；点击「保存」才写入该皮肤的个人配置，保存其他皮肤不会切换正在使用的皮肤。控件初始显示皮肤默认值，调回默认值即恢复跟随皮肤。恢复皮肤默认和放弃修改是图标按钮，悬停显示说明；在组件页里恢复皮肤默认只清空这个组件的设置，也需要保存才生效，关闭设置会丢弃未保存的草稿。窗口尺寸在组件页的「窗口」里调整。个人配置不修改皮肤原文件。

展示框和历史记录解锁后，可拖动四边或四角独立调整宽高，文字保持字号并重新换行。窗口支持 160–8192 × 96–8192 逻辑像素，字号支持 8–200 px，行高支持 1–3 倍。很矮的历史窗口会收起标题并压缩上下留白，为消息保留显示空间。

| id | 名称 | 标签 | 特点 |
|---|---|---|---|
| `nanatype.machine_learning` | 机器学习 | minimal, game | 石墨底、冷白正文与淡紫节点网络；字符快速演算后锁定，整段乱码随机消隐 |
| `nanatype.crayon` | 蜡笔画 | cute, elegant | 米白画纸、柔彩蜡笔与小花涂鸦，深色彩铅文字；静态 GPU 材质 |
| `nanatype.halo` | 光环 | classic, minimal | 默认。精简蓝白圆润卡片、轻阴影、天蓝胶囊名牌，无右上角动效 |
| `nanatype.sonnet` | 十四行诗 | elegant, minimal | 透明诗句字幕，中文文楷与英文花体；逐字金光、星火光丝，整段同步化为光尘 |
| `nanatype.love_letter` | 情书 | cute, elegant | 象牙罗纹信笺、横格与链纹、酒红火漆，From 花体署名；文楷按笔顺错峰书写，整段同步消融，见[情书说明](love-letter.md) |
| `nanatype.night` | 夜色 | classic | 霓虹灯管招牌：茄紫黑底、品红灯管与卡扣，姓名是点亮的一段字；换句时灯管闪两下 |
| `nanatype.parchment` | 羊皮纸 | classic, elegant | 犊皮纸、双压线框、四角卷草，内压金线的皮签名牌，宋体 |
| `nanatype.adv` | ADV 经典 | game | 1280 宽电影遮幅：上方透明渐入深黑、白色细线，宋体白名带短下划线 |
| `nanatype.rpg` | RPG 窗口 | game, retro | 皇家蓝搪瓷窗、三层倒角、独立名牌小窗与像素字，等待时水晶跳动 |
| `nanatype.vanilla` | 香草 | streaming, minimal | 瑞士编辑版式：暖白直角纸面、香草荚深棕竖线、栏目式姓名与对位十字 |
| `nanatype.bubble` | 气泡 | streaming, cute | 糖果贴纸：浅粉底、深梅粗描边、粉色错位阴影、糖果胶囊名牌与弹性爱心 |
| `nanatype.subtitle` | 字幕 | streaming, minimal | 无框，居中粗描边白字；姓名为金色描边字，不加底板 |
| `nanatype.livechat` | 直播弹幕 | streaming | 圆形头像、纯文字姓名、圆角评论气泡与 LIVE 标识 |
| `nanatype.comic` | 漫画 | game, cute | 黑白印刷加印刷黄：粗细变化的墨线、尖尾巴、两角网点、速度线与倾斜黄色说明框 |
| `nanatype.terminal` | 终端 | retro, minimal | 琥珀荧光屏、标题栏路径与忙碌符号、极淡扫描线、空心光标 |
| `nanatype.pixel` | 掌机像素 | game, retro | 四阶绿色、阶梯框与像素凹槽、像素字 |
| `nanatype.sakura` | 樱花 | cute | 半透明粉色毛玻璃、无尾巴，花枝越出右上角、框外几片落瓣，小樱花引出姓名 |
| `nanatype.ink` | 水墨 | elegant | 生宣留白、底边一笔干笔，墨竹出血越框，朱印落款与楷体 |
| `nanatype.echo_vanilla` | Echo-Live 原版 | streaming, minimal | 还原 Echo-Live 原版：白底、顶部灰线、右上角三角、名字左凸、底部菜单栏 |
| `nanatype.echo_glass` | Echo-Live 玻璃 | streaming | 还原 Echo-Live 玻璃：自下而上黑色渐变、黑边白字、菜单栏靠右 |
| `nanatype.echo_bubble` | Echo-Live 气泡 | streaming, cute | 还原 Echo-Live 气泡：白色圆角框、灰色粗边、右下硬投影 |
| `nanatype.echo_void` | Echo-Live 虚空 | streaming, minimal | 还原 Echo-Live 虚空：完全透明，只有黑字和灰色菜单栏 |
| `nanatype.gothic` | 蔷薇哥特 | streaming, elegant | 教堂立面：两扇彩窗尖窗、山墙玫瑰窗、锡银窗棂与酒红阅读面 |
| `nanatype.celestial` | 星月魔法 | streaming, elegant | 以右下角为圆心出血的黄铜星盘、新月与穿过正文背后的淡星弧 |
| `nanatype.forest` | 森林精灵 | streaming, cute | 鼠尾草绿衬卡上的标本纸、纸胶带名牌、越出上沿的蕨叶与标本签 |
| `nanatype.tidal` | 潮汐水族馆 | streaming, elegant | 起伏水线为上沿，水母伞体浮出水面，珍珠名牌漂在水线上 |
| `nanatype.lantern` | 朱砂华灯 | streaming, elegant | 黑漆朱框描金，横梁垂下两盏灯笼悬在框外，暖光映在漆面上 |
| `nanatype.citrus` | 柠檬汽水 | streaming, cute | 薄荷网点上的斜切汽水标签、从角上出血的柠檬片与倾斜贴纸名牌 |

![内置皮肤一览](skins-preview.png)

设置 › 皮肤 顶部的预览卡会用示例台词实时画出所选皮肤（含个性化设置），点击某一行即可预览而不切换（行尾的“⋯”菜单里有复制、导出等操作）；标签和浅色 / 深色可用来筛选列表。水墨保留开放授权墨竹素材，程序版画携带同源静态回退，复杂花枝与卷草使用原创透明纹理；想改造它们时用「复制为可编辑」。缩略图使用与展示框相同的静态装饰、尾巴与表面绘制，并为外扩装饰和阴影留出空间；无继续提示的皮肤不显示占位圆点。

内置皮肤的设计原则是“文字优先”：正文区域保持稳定，装饰只在不影响阅读的位置出现；关闭高级动效后仍保留静态外观。窄窗和长昵称会使用响应式布局，个人调整只写入用户设置，不修改包文件。具体设计取舍见[皮肤重设计](skin-redesign.md)，属于项目记录。

历史记录延续展示框的名牌、框线和排版：纸张主题使用静态纤维、双线或朱印；六套新增主题各自保留酒红装订、星轨、装订孔、玻璃水线、朱砂印章和薄荷纸层。历史装饰保持静态，不执行展示框的动效。主播和观众的姓名底板、无图头像遵循同一套皮肤配色，真实头像保留原图。掌机像素和 RPG 的正文、姓名、时间与引用使用 12px 的整数倍字号；字幕不显示头像。

皮肤发布前应在默认宽度和窄窗中检查长昵称、多行正文、回复引用、对比度和行距。贡献者可参考[渲染优化验证记录](rendering-performance.md)与[皮肤艺术方向](skin-art-direction.md)中的检查方法。

水墨直接叠加大都会博物馆开放图像中郑燮 [Bamboo and Poem](https://www.metmuseum.org/art/collection/search/52946) 的墨竹局部（Public Domain）。只裁切并去掉纸底，不重绘线条或改色；来源与处理记录随皮肤附在 `ink/ART-LICENSE.txt` 中。

### Echo-Live 设计来源

`echo_vanilla`、`echo_glass`、`echo_bubble`、`echo_void` 四套皮肤的设计参考自 [sheep-realms/Echo-Live](https://github.com/sheep-realms/Echo-Live)，原作者为 Sheep-realms 及该项目贡献者。NanaType 使用本地 TOML 皮肤格式实现和适配这些样式。原项目采用 GPL-3.0-or-later，详见其 [授权协议与声明](https://github.com/sheep-realms/Echo-Live/blob/master/copyright.md)；本地清单中的 CC0-1.0 声明仅覆盖 NanaType 自身的贡献。

## 音效包

音效包是声明 `capabilities = ["sounds"]` 的包，根目录有 `sounds.toml`，内容与皮肤的 `[sounds]` 表相同：

```toml
[sounds]
open = "sounds/open.ogg"
[sounds.typing]
files = ["sounds/key-1.wav", "sounds/key-2.wav"]
volume = 0.5
max_voices = 1                    # 可选，默认 1；超出时让最早的打字音快速淡出（0 = 不限制）
fade_out_ms = 15                  # 可选，默认 15；快速退场的淡出时长（毫秒）
[sounds.keys] # 可选；不写时输入按键音复用 sounds.typing
files = ["sounds/key-1.wav", "sounds/key-2.wav"]
enter = "sounds/enter.wav"
backspace = "sounds/backspace.wav"
volume = 1.0
pitch_jitter = 0.03
backspace_pitch = 1.0
max_voices = 2                    # 可选，默认 2
fade_out_ms = 20                  # 可选，默认 20
[sounds.se]
coin = "sounds/coin.ogg"
```

在 **设置 › 外观与播放 › 声音与打字音 › 音效包** 中选择后：音效包定义了 `typing` 就替换皮肤的打字音及其节奏（`every_n`、`skip_punct` 等）；定义了 `keys` 就替换输入窗口按键音（省略 `keys` 时自动复用音效包的 `typing.files`）；定义了 `open`、`advance` 就替换对应音效；`se` 按名字覆盖或补充，皮肤的其他命名音效保留，写给皮肤的 `[se=…]` 标记照常发声。引用的文件必须在包内（或依赖包中，`pkg:<包ID>/<路径>`），缺失时整包拒绝加载。

选中的音效包被删除、无法加载或在当前构建中不可见时，暂用皮肤自带的音效并提示一次，设置保持不变。音效包可以和皮肤放在同一个包里（`capabilities = ["skin", "sounds"]`）。

## 历史窗口的通用布局

`history.group_speakers` 控制相邻同一说话人的消息是否共用姓名栏；`history.padding` 是无面板时的上、右、下、左内边距（也支持单值或 `[垂直, 水平]`），`history.margin` 是上、右、下、左外边距；`history.row_padding` 是每行的水平留白，`history.column_inset` 是正文列旁额外预留的宽度。头像尺寸与 `history.text.size` 由皮肤配置，用户个性化设置正常覆盖，不存在按皮肤 ID 改写的流程。

新消息按 `history.entrance` 入场：`slide_up` 上移、`fade` 淡入、`slide_left`／`slide_right` 从左／右滑入、`drop` 从上方落下、`pop` 从下角弹出、`stamp` 由大到小盖下、`unfold` 自上沿展开、`tilt` 斜着放下再摆正；`none` 为直接出现。`history.entrance_ms` 是入场时长（默认 220），`history.entrance_ease` 是曲线：`smooth` 快出缓停、`gentle` 两头都慢、`overshoot` 略微冲过再回落、`linear` 匀速。已在屏幕上的消息用同样的时长滑到新位置（`overshoot` 时按 `smooth`）：新消息把列表顶上去时整体上移，最早一条因显示条数上限移出时下面的消息补上空位。框架默认 `none`，全部内置皮肤都按各自主题选了入场方式和节奏（气泡弹出、信纸展开、花灯落下、像素与终端近乎瞬间）。减弱动态时只保留淡入。

`history.name_format` 改写名字的写法（`"【{name}】"`、`"> {name}"`），事件卡片里的昵称不受影响；`history.align = "center"` 把名字和台词居中，适合字幕、诗行这类没有头像的皮肤；`[history.separator]` 在两位说话人之间画一条分隔线，适合没有气泡的记录式排版；`[history.recede]` 让旧消息逐条变淡，最新一条保持不透明，搜索时全部恢复。

礼物、醒目留言、上舰等属于事件行。皮肤在 `[history.event]` 里为它们设计单独的样子（卡片、通知条或气泡，标记、金额牌、平台价位色），`gift`、`super_chat`、`member` 可以逐项覆盖；没写的字段回落到消息样式，所以不写这一节的皮肤把事件显示成普通弹幕。全部内置皮肤都有各自的事件样式。

## 清单

```toml
[meta]                           # 以下身份字段实际放在 package.toml 根层；此处为字段索引
id = "my.sakura"                  # a-z 0-9 . - _，最长 64
version = "1.0.0"
min_app = "0.1.0"                 # 需要的 NanaType 最低版本
base = "nanatype.halo"            # 可选：继承的皮肤
name = { zh-CN = "樱", en-US = "Sakura", ja-JP = "さくら" }
description = { zh-CN = "粉色樱花", en-US = "Pink blossoms" }   # 选择器里的一句话介绍（可选）
author = "你的名字"
license = "CC-BY-4.0"
preview = "preview.png"
tags = ["cute", "streaming"]      # 选择器里的分类：classic streaming game retro cute elegant minimal

[design_system.palette]           # 内容配色；不影响设置、工具栏等通用界面
appearance = "light"              # light | dark，皮肤选择器的明暗分类
accent = "#e86a92"                # 装饰、引用昵称、行内标签等的强调色
surface = "#ffffff"               # 编辑器行内标记的底色参考
text = "#3a2230"                  # 内容文字对比描边的候选色

[fonts.body]                      # 台词字体；name（名牌）、accent（装饰文字）同理
file = "fonts/LXGWWenKai.ttf"     # 随皮肤分发的字体（可选）
families = ["LXGW WenKai", "Microsoft YaHei UI", "PingFang SC"]   # 按顺序取第一个已安装的
weight = 500

[dialogue]
region = [760, 150]               # 对话区域（逻辑像素）
overscan = 18                     # 四周透明边距，防止跳动 / 描边被裁切
padding = [22, 20, 14, 20]        # 文字内边距：上 右 下 左（也支持单值或 [垂直, 水平]）
background = "images/bg.png"      # 可选
overflow = "scroll"               # 长文本：clip 裁掉 / scroll 跟随滚动（默认）/ page 满页后等待并清空
                                  # / ticker 不自动换行，打到框尾时整行横向推进（竖排时沿列推进），显式换行仍按 scroll 上滚
overflow_auto_ms = 1500           # page 模式下满页自动翻页的等待时间；省略则等继续键

[dialogue.box]
# surface = "primary"             # 可选：对齐到 design_system.surfaces.primary，仅写差异字段（支持 primary / card / pill / panel / track / fill / custom:<id>）
# contour = "rounded"             # 可选：用 Painter 绘制连续圆角与曲线尾巴
color = "#ffffffee"
border_color = "#f0cfdc"
border_width = 2
radius = 18
frame = { image = "images/frame.png", slice = [24, 24, 24, 24], scale = 1 }   # 九宫格贴图，替代上面的绘制
# repeat = false                 # 九宫格中心默认拉伸；true 使用平铺
width_fraction = 1.0              # 框宽占区域的比例
gradient = { angle = 160, stops = [[0, "#ffffff"], [1, "#ffe9f1"]] }   # 渐变，画在 color 之上
radii = [4, 18, 18, 18]           # 四个角分别的圆角：左上 右上 右下 左下（替代 radius）
border_widths = [0, 0, 0, 4]      # 四条边分别的宽度：上 右 下 左（替代 border_width）
border_style = "solid"            # solid | dashed | dotted
shadows = [                       # 最多 4 层统一阴影/外发光/内框层；inset = true 为内阴影或内框
    { color = "#e86a9260", blur = 12 },
    { color = "#00000030", dy = 3, blur = 8 },
    { color = "#ffe4ee", spread = 2, inset = true },
]
margin = [0, 0, 26, 0]            # 在区域内为尾巴、装饰留出的空间：上 右 下 左

[dialogue.tail]                   # 可选：对话气泡的尾巴，自动沿用框的填充和边框
side = "bottom"                   # top | right | bottom | left
at = 0.15                         # 尾巴根部在这条边上的位置（0–1）
width = 34                        # 根部宽度
length = 24                       # 伸出框外的长度
lean = -10                        # 尖端沿边偏移
shadow = true                     # 为尾巴复制框的硬阴影（blur = 0 的外阴影）
# color = "#ffe6ef"               # 填充，默认是框的颜色

[[dialogue.decor]]                # 装饰，可写多个（最多 16 个）
# image = "ink/stroke.png"        # 可选：透明图片素材，按原始比例完整放入 size
# motif = "blossom"               # 可选：曲线图形，代替 polygon 和普通矩形填充
anchor = "top_right"              # 装饰自己的这个点对齐框的同名点，再加 offset
offset = [-18, -14]
size = [26, 26]                   # 像素，或框尺寸的百分比如 "56%"
# inset = [5, 5, 5, 5]            # 改为距四边的距离（可为负），用于内框线、底衬
text = "✦"                        # 可选：居中画一个字符（最多 8 个字）
text_color = "accent"
text_size = 22
font = "accent"                   # body | name | accent
rotate = 12                       # 顺时针角度
layer = "above"                   # above：画在框上；below：画在框下
when = "always"                   # always | speaker（仅在有名牌时显示）
                                  # | display（只在展示框与皮肤预览中画，输入窗不画；
                                  #   用于仿菜单栏这类看起来能点的装饰）
# motion = { kind = "float", period_s = 6, amplitude = 1.5, phase = 0 }
# 也可以有 color、gradient、radius、radii、border_color、border_width、
# border_widths、border_style、shadows、opacity，
# 以及 polygon = [[0, 0], [100, 0], [50, 100]]（按装饰尺寸的百分比裁成多边形，3–8 点）

[dialogue.text]
color = "#3a2230"
size = 28
line_height = 1.4
letter_spacing = 0                # 字间距（像素）；history.text 同样可写
stroke = { color = "#ffffff", width = 2 }
shadow = { color = "#00000055", dx = 1, dy = 1, blur = 2 }
align = "start"                   # start | center | end

[dialogue.nameplate]
color = "#e86a92"
text_color = "#ffffff"
size = 18
radius = 10
padding = [10, 4]
anchor = "top_left"               # 名牌自己的这个点对齐框的同名点
offset = [16, -12]                # 再偏移；负值压在边框上
frame = { image = "images/nameplate.png", slice = [8, 8, 8, 8] }
# 完整框图可指定 layout_inset = false，保留九宫格切片而不增加布局内边距；默认 true。
stroke = { color = "#000000", width = 3 }   # 名字描边
text_shadow = { color = "#e86a92", blur = 8 }
gradient = { angle = 90, stops = [[0, "#ff8fb8"], [1, "#ffb3cf"]] }
radii = [10, 10, 10, 2]
border_color = "border"
border_width = 2                  # 或 border_widths = [0, 0, 2, 0] 只画下划线
shadows = [{ color = "#00000040", dx = 3, dy = 3 }]
rotate = -3

[dialogue.portrait]               # 立绘 / 头像
visible = true
side = "left"
size = [180, 220]
image = "images/portrait.png"
variants = { smile = "images/portrait-smile.png", angry = "images/portrait-angry.png" }

[dialogue.continue]               # 等待继续时的指示符
glyph = "▼"
color = "#e86a92"
size = 16
image = "images/continue.png"     # 可选：用图片代替字符
frames = 1                        # 图片是横向排列的多帧精灵图时填帧数
fps = 8
image_size = [22, 22]
anchor = "bottom_right"
offset = [-14, -8]
motion = "bob"                    # bob（浮动）| blink（闪烁）| pulse（缩放）| none
period_s = 0.83                   # 一个动作周期
bob_px = 3
# glyph = "" 且没有 image 时不显示

[dialogue.reveal]                 # 打字节奏
base_ms = 50                      # 每个拉丁字符
cjk_factor = 2.0                  # 中日韩字符等于几个拍子
space_ms = 50                     # 每个空格
punct = { comma_ms = 120, stop_ms = 260, ellipsis_ms = 300 }
entrance = { kind = "fade", ms = 140 }   # none | fade | pop | slide_up

[history]                         # 历史记录（直播弹幕风格）
width = 420
height = 560
avatar = { shape = "circle", size = 40, ring_color = "#ffffff", ring_width = 2 }   # circle | square | none
# 头像还可写 color（无图头像的底色，默认强调色渐变）与 radius（square 的圆角，默认边长的 18%）；
# 主播与观众共用皮肤的无图头像配色和姓名样式；真实头像仍显示原图
name_color = "#e86a92"
name_size = 14
name_stroke = { color = "#000000", width = 2 }
name_plate = { color = "accent", text_color = "#ffffff", radius = 9, padding = [9, 2], border_color = "border", border_width = 1 }   # 名字底板（可选）；支持 contour、gradient、border_widths 和 shadows
gap = 10                         # 间距参考：stack 按字号控制在 12–20px；同作者连续消息 8–12px；inline 8–14px
entrance = "slide_up"             # none | slide_up | fade | slide_left | slide_right | drop | pop | stamp | unfold | tilt
entrance_ms = 220                 # 入场时长（毫秒，0–2000），屏幕上的消息让位也用它
entrance_ease = "smooth"          # smooth | gentle | overshoot | linear
name_format = "【{name}】"        # 名字的写法，必须包含 {name}，最多 32 个字
align = "start"                   # start | center（名字与台词居中；inline 布局不适用）
layout = "stack"                  # stack：名字和时间在气泡上方 | inline：名字、台词、时间同一行（聊天记录式）
                                  # stack 下同一人 2 分钟内的连续消息合并：只有第一条显示头像、名字和时间
name_width = 96                   # inline 时名字栏宽度；窄窗自动缩短，保留正文和 @ 标签空间
name_weight = 700
time_size = 11                    # 默认比名字小 3（也用于“主播/观众”角色标签）
time_color = "#8aa0b4"            # 时间与角色标签的颜色
time_seconds = false              # true 显示 HH:MM:SS
hide_latest = false               # true：展示框上还显示着的那句先不进历史（设置 › 历史记录 可覆盖）
# 整个列表背后的面板（可选）；支持 surface = "panel" 对齐到设计系统，以及 gradient / radii / border_widths / border_style / shadows
panel = { color = "#edeef0", border_color = "#888888", border_width = 0, radius = 0, padding = [18, 18, 18, 18], margin = [0, 0, 0, 0] }   # padding 与 margin 均为 CSS 顺序：上 右 下 左
title = { text = "HISTORY", color = "#606266", size = 21, weight = 600, background = "#ffffff", height = 42, padding = 18 }   # 面板顶部标题栏（可选）

[history.bubble]                  # 可选：消息气泡；支持 surface = "card" 对齐设计系统并仅覆盖差异字段
color = "#ffffffee"
border = "#f0cfdc"
border_width = 1
radius = 14
radii = [4, 14, 14, 14]
gradient = { angle = 135, stops = [[0, "#fff0f5"], [1, "#ffe1ec"]] }
shadows = [{ color = "#00000020", dy = 2, blur = 8, spread = 0 }]  # spread：阴影扩张距离，内阴影可用于双线压印
padding = [8, 12]                 # 气泡内边距：垂直 水平（或单值 / [上, 右, 下, 左]）
frame = { image = "images/bubble.png", slice = [12, 12, 12, 12] }

[[history.decor]]                 # 面板上的装饰，字段同 [[dialogue.decor]]（when 和 motion 不适用；历史装饰保持静态）
anchor = "top_right"
size = [11, 11]
polygon = [[0, 0], [100, 0], [100, 100]]
color = "#00000026"
# 纸张主题可用 motif = "paper" 绘制固定、稀疏的纸纤维；不加载图片或逐帧生成噪声。

[history.text]
color = "#3a2230"
size = 18

[history.separator]               # 两位说话人之间的分隔线（可选）；同一人的连续消息之间不画
color = "#1e1e1e2e"               # 可写颜色角色，默认 border
width = 1
inset = 0                         # 两端留空
fade = true                       # 两端渐隐

[history.recede]                  # 旧消息逐条变淡（可选）
step = 0.12                       # 每往上一条减少的不透明度
floor = 0.4                       # 最低不透明度

[history.chat]                    # B 站弹幕行（设置 › 历史记录 › 弹幕 打开后出现）
text_scale = 0.88                 # 弹幕文字相对 history.text 的大小
bubble_opacity = 0.7              # 整个弹幕气泡底板的不透明度（含渐变、边框、阴影与九宫格图片）；正文保持不透明

[history.event]                   # 礼物、醒目留言、上舰等事件行；不写这一节时事件行与弹幕行完全相同
layout = "card"                   # bubble：与消息行同样排版（默认） | card：整行宽的卡片，头像、昵称、金额都在卡片内 | notice：整行宽的一条通知，不带头像，昵称与内容同一行
color = "#fff0f5"                 # 以下外观字段写了任意一个，事件行就画自己的底板而不是消息气泡；
border_color = "#f2c4d5"          # 没写的那几项沿用 [history.bubble] 的 color、border、border_width、radius
border_width = 1.5
radius = 16
# 也支持 gradient、radii、border_widths、border_style、shadows、contour、material、border_material
padding = [14, 10]                # 水平 垂直，默认同 history.bubble.padding
text_color = "#6b2141"            # 默认同 history.text；与底色对比不足 4.5:1 时自动改用黑或白
name_color = "#c2416f"            # 卡片和通知里的昵称；bubble 布局且没有 name_plate 时也用于气泡上方的昵称
icon = "✿"                        # 正文前的标记，最多 8 个字，用 fonts.accent
icon_color = "accent"             # 默认同昵称颜色
price_color = "none"              # 平台按金额给的颜色（醒目留言的价位色）用在哪：none | fill（整块底色，文字自动取黑或白）| border | badge（只染金额牌）
opacity = 1.0                     # 底板不透明度；有自己的底板时默认 1，否则同 history.chat.bubble_opacity
text_scale = 0.88                 # 默认同 history.chat.text_scale
badge = { color = "accent", text_color = "#ffffff", radius = 999, border_color = "#ffffff", border_width = 0 }   # 金额牌（¥30）；不写 badge 且 price_color 不是 badge 时不显示金额牌，醒目留言的金额留在正文开头

[history.event.super_chat]        # 按类别覆盖：gift（礼物）、super_chat（醒目留言等付费留言）、member（上舰、会员）
price_color = "badge"             # 字段与 [history.event] 相同，逐项覆盖；没写的字段沿用 [history.event]，再没有就回落到消息样式

[history.event.member]            # 换了 color 的类别不继承 [history.event] 的 gradient
color = "accent"
icon = "★"

[history.reply]                   # 回复弹幕的台词，气泡上方的一行引用：头像 · 昵称：原文（inline 布局时在整行上方，对齐台词栏）
visible = true
size = 12                         # 默认是正文的 62%
color = "#7a6070"                 # 原文颜色，默认同正文，可写颜色角色；昵称用 accent
opacity = 0.8

# 引用昵称使用 fonts.name，原文使用 fonts.body；继承当前展示区域 text 的描边和阴影。
# 透明底且未指定描边时，引用文字补一层细对比描边，避免直播背景吞掉文字。
# 透明历史中未设描边的浮空昵称、时间和无底板正文也采用细对比描边，保留原配色。

[dialogue.reply]                  # 对话框上的回复引用，字段同 [history.reply]
visible = true                    # 用户也可在 设置 › B 站直播 › 弹幕面板 里关闭

[mention]                         # 台词里的 [at=…]：带头像和昵称的标签，输入框、对话框和历史记录一致
fill = "accent"                   # 标签底色，可写颜色角色；与 text_color 对比不足 4.5:1 时自动加深
text_color = "#ffffff"            # 始终照用；标签下不画台词的阴影或发光
scale = 0.82                      # 相对周围文字的字号
avatar = true                     # 昵称前显示头像

[sounds]
typing = { files = ["sounds/key1.ogg", "sounds/key2.ogg"], volume = 0.6, pitch_jitter = 0.05, every_n = 1, min_interval_ms = 30, skip_punct = true, max_voices = 1, fade_out_ms = 15 }   # skip_punct：标点不出声；max_voices/fade_out_ms：防重叠上限与快速淡出毫秒数
open = "sounds/open.ogg"          # 一句开始
advance = "sounds/advance.ogg"    # 按继续
se = { coin = "se/coin.ogg", boom = "se/boom.wav" }   # [se=coin]

[effects]                         # 逐字动效的默认幅度
shake_px = 1.6
shake_hz = 14                     # 抖动频率
wave_px = 3
wave_period_s = 1.2               # 波浪一个周期的秒数
jump_px = 6
jump_period_s = 0.9               # 跳动一个周期的秒数
rainbow_period_s = 2.4
screen_shake_px = 6
contrast_guard = 3.0              # 自带颜色的文字与框色对比低于 3:1 时加 1.5px 描边（0 = 关）
```

## 受限 WGSL 动效

包根目录的 `package.toml` 声明 `format = 1`、`schema = 6` 与 `capabilities = ["skin"]`；`skin.toml` 通过 `shaders` 表定义效果，并用 `shader_effects` 或装饰的 `shader` 引用。旧格式不再支持。导出会携带依赖与完整资源，包可离线独立加载。数组整体替换，`shader_effects = []` 清空继承的展示框效果，`decor = []` 清空装饰效果。命名效果表按键合并；继承来的效果若不再被引用就不绘制。

```toml
# package.toml
format = 1
schema = 6
id = "my.aurora"
version = "1.0.0"
capabilities = ["skin"]
base = "nanatype.halo"
[dependencies]
"nanatype.halo" = "2.1.0"

# 以下保存为 skin.toml
[shaders.world]
source = "effects/aurora.wgsl"
period_s = 12                    # 0.5–3600 秒
intensity = 0.16                 # 0–1，最终由宿主乘入透明度
textures = []                    # 最多两张皮肤内图片，采样返回线性 RGBA
params = [0.35]                  # 最多八个有限浮点数

[[dialogue.shader_effects]]
shader = "world"
target = "background"           # background | border | artwork

[[dialogue.decor]]
shader = "world"                # 在此装饰的形状内叠加效果
motif = "moon"
color = "#B5A1E8"
anchor = "top_right"
offset = [-12, -12]
size = [36, 36]
```

WGSL 文件只实现 `fn effect(input: EffectInput) -> vec4<f32>`，可添加纯辅助函数。返回非预乘的线性 RGBA；宿主限制颜色范围、乘入覆盖遮罩及强度，然后预乘并交由输出管线完成色彩转换。正文、姓名和引用始终在这些效果之上，效果不能读取画面或改变文字。

`EffectInput` 包含 `uv: vec2<f32>`（局部 0–1）、`size: vec2<f32>`（逻辑像素）、`phase: f32`（循环相位 0–1）、`seed: f32`（固定种子）；`line_age` / `speaker_age` 是对应事件后的秒数，`reveal` 是当前页面的打字进度，`waiting` 为 0 或 1；`base`、`accent`、`border`、`text` 为线性 `vec4<f32>` 主题色；`params0` / `params1` 各包含四个参数，未提供的值为零。

宿主提供 `sample0(uv)`、`sample1(uv)`、`particles(uv, phase, seed)` 和 `param(i)`。采样仅访问声明的图片，UV 限制在图片边缘，没有绑定图片时返回透明。`particles` 使用固定十六个点，无需跨帧状态。`param(i: u32) -> vec4<f32>` 读取 `bindings` 的第 `i` 项（见[皮肤参数](#皮肤参数)），未绑定的槽为零。程序可用 phase、三角函数和固定种子组合流光、焦散、星环、气泡及短暂事件响应。

着色器接口版本为 ABI 2：在 ABI 1 的基础上增加了 `param(i)` 及其绑定。`param` 与 `fx_` 前缀一样由宿主保留，自定义同名函数会被拒绝。

```toml
[shaders.art]
source = "art.wgsl"
bindings = [
    [34, 100, 100, 40],                     # 字面量
    ["ear_height", "ear_width", "tail", 3], # 最多四个标量：数值原样，布尔为 0/1，枚举为选项序号
    "fur",                                  # 颜色：线性 rgba（直通 alpha），与 base/accent 一致
]
owns_continue = true                        # artwork 播放时由程序自绘继续提示
```

`bindings` 最多 64 项，每项占一个 `vec4`。文本参数不能绑定，颜色参数只能单独占一项。参数变化只更新这块 uniform，不会重新编译着色器。`owns_continue = true` 只对 `target = "artwork"` 的程序生效：程序正在播放时宿主隐藏 `dialogue.continue`；冻结、关闭高级效果或编译失败时宿主照常绘制，所以静态画面也有继续提示。

```wgsl
fn effect(i: EffectInput) -> vec4<f32> {
    let wave = 0.5 + 0.5 * sin(i.uv.x * 12.0 + i.phase * 6.28318);
    let event = 1.0 - clamp(i.line_age, 0.0, 1.0);
    return vec4(i.accent.rgb, wave * (0.15 + event * 0.15));
}
```

限制：每框最多四个效果实例，最多十六个命名定义；源码 UTF-8、单份最多 64 KiB，除制表符和换行外不得含控制字符；IR 和按调用展开的复杂度各最多 4096 节点，调用深度最多八层；单条语句（两个 `;`、`{`、`}` 之间）最多 256 个运算符、调用、逗号、成员访问和下标，单个表达式的运算嵌套最多 64 层，`if`/`switch`/`{}` 嵌套最多 32 层，超出时用 `let` 拆开。用户函数禁止循环、自定义入口、全局变量、绑定、指针接口、原子、存储资源、discard、扩展和诊断指令；`compute`、`workgroup`、`storage`、`ptr`、`atomic…`、`texture_storage_…`、`textureStore`、各类 barrier、`arrayLength` 与 `subgroup…` 在源码中出现即拒绝（注释除外）；`fx_`、`nm_`、`__` 为宿主保留前缀。合并宿主包装后的模块只能有宿主的顶点与片元两个入口，从不运行计算着色器。固定数组最多 64 个元素，单个类型最多 4096 字节，单函数局部变量最多 16 KiB。每张纹理最长边 2048，单皮肤解码后的纹理最多 32 MiB；代理的纹理与遮罩缓存总预算 64 MiB。

运行时隔离：WGSL 校验在独立线程上进行，校验器的崩溃只让该着色器报错，皮肤其余部分照常加载。GPU 编译同样在独立线程、错误作用域内进行，失败则禁用该效果。所有皮肤程序共享每秒的 GPU 预算（单像素展开复杂度 × 覆盖像素，按每次绘制累计，约为最重的内置主题以 60 fps 铺满 3840×2160 的 1.6 倍）：一秒内超出时，花费最多的程序先被冻结（按关闭动效绘制），已冻结仍超出则停用，并给出提示。GPU 设备丢失后，丢失前两秒内绘制过的程序记一次，第二次即停用。崩溃保护把首次绘制的程序记入 `config/shader-guard.json`，正常绘制约两秒或 120 次后移除；若应用或驱动在此期间退出，下次启动起该程序保持停用。关闭再开启“皮肤高级效果”会清除这些停用和冻结记录并重试；皮肤改动程序后哈希改变，也会重新试用。`materials.*` 由界面框架绘制，受同样的预算和崩溃保护，所在设备也绘制过效果时同样参与设备丢失计数：框架在每次编译和绘制前询问宿主，并按形状面积或文字绘制范围计费；材质本身是静态的，没有可冻结的动画，超出预算即停用，被停用的材质按原有样式绘制。这些措施在故障发生后止损，不能阻止单次驱动故障。

`cargo run -p nanatype-skin --example check_package -- <包>` 会同时列出每个着色器的表达式嵌套深度。

设置 › 皮肤 › 皮肤高级效果 默认开启；减少动态效果时停用本节的动态 WGSL，保留下节的静态通用材质。编辑器、历史和缩略图保持静态，预览卡点“播放动效”才播放当前主题。循环只请求绘制帧，皮肤的独立循环默认 30 fps，可在设置 › 皮肤 › 皮肤刷新率 改为 60 fps；展示框的打字与逐字动效不受该设置限制。设置 › 皮肤 › 皮肤动态效果 默认开启；关闭后所有皮肤程序和光带按减少动态效果的方式冻结，每个程序只在离屏绘制一帧静止画面，之后每帧直接复制这张画面（尺寸、缩放或设备变化时重画一次），不再逐帧运行着色器；静态通用材质不受影响。导入错误显示文件路径和 WGSL 诊断（行列号直接对应皮肤文件）；无效热重载保留上一份有效皮肤，GPU 编译失败则禁用该效果并保留静态外观。

完整作者示例见 [aurora/skin.toml](examples/aurora/skin.toml)，可直接导入 [aurora.ntpkg](examples/aurora.ntpkg)。六套新内置主题每套使用一个 WGSL、一张透明装饰纹理、零自定义参数、零装饰节点，构图和静态回退见[设计说明](skin-art-direction.md)，素材参考与矢量源图见[来源记录](skin-art-sources.md)。

`target = "artwork"` 用于完整画面：程序自行绘制透明轮廓、材质、边框和装饰，宿主提供展示框矩形画布，不再使用原有框体的覆盖遮罩。多个 artwork 实例按 `shader_effects` 的顺序叠加；单个程序超出节点上限时，可以拆成背层和前层。配置 `dialogue.box.frame` 作为完整静态回退；可以运行 `cargo run -p nanatype --example skin_artwork -- crates/skin/builtin` 重新烘焙内置图，用 `-- --package <目录> [--preset <预设>] [--out <png>] [--at <毫秒>] [--scale <倍数>]` 烘焙一个包（按顺序叠加它的全部 artwork 层；`--at` 渲染 16 秒循环中的其他时刻，用于检查动效；`--scale` 按高分屏倍数渲染，用于检查线宽和抗锯齿）。`cargo run -p nanatype-skin --example check_package -- <目录或 .ntpkg>` 按应用的方式校验包，并列出每个着色器的 IR 与展开成本；超出上限时也会报告。回退与 WGSL 都绘制在正文、引用和姓名之前；未声明静态回退的第三方程序在关闭动效时不提交用户代码；`static_fallback = true` 的响应式版画冻结时钟以保留完整材质和装饰，停止申请动画帧。

## 内容配色参考（design_system.palette）

`[design_system.palette]` 定义皮肤的语义色板（`appearance`、`accent`、`surface`、`surface_alt`、`surface_subtle`、`border`、`text`、`text_muted`、`text_on_accent` 及可选的 `success`/`warning`/`danger`）。`appearance` 用于皮肤选择器的明暗分类；`accent` 提供装饰、引用昵称和行内标签等的强调色；`surface` 用于编辑器行内标记的底色；`text` 为内容文字的对比描边提供候选色。

界面明暗由设置 › 常规 › 界面外观决定，默认跟随系统。历史记录是否显示时间由设置 › 历史记录决定，列表统一从内容区顶部排列。

通用界面使用 NanaUI 标准浅色、深色配色及固定强调色，保留现有圆角、间距、卡片阴影和动效。皮肤的个性化强调色只影响皮肤内容，不改变应用按钮或选中状态。

## 通用材质

![蜡笔画实际渲染](crayon-preview.png)

Schema 6 皮肤可以使用 NanaUI 的通用片元材质，在框体或字形内部绘制纹理。蜡笔画皮肤使用静态纸纹、蜡笔边框和彩铅排线；正文、姓名、引用和注音采用对应区域的文字材质，编辑器不启用文字材质。

2026-10-18 的 Windows 离屏 GPU 验收：材质参数变化不重新塑形、不重新栅格化、不上传字形；无材质及恒等材质的输出与原生路径逐像素一致。连续静态帧相同且不请求动画，关闭再开启高级效果恢复原像素；加入蜡笔画后原有 24 套展示框与基线逐像素一致。复查蜡笔画的展示框、历史、长姓名、引用、300px 窄窗与 2× 截图：

```powershell
$env:NANATYPE_MATERIAL_AUDIT = '1'
$env:NANATYPE_THEME_AUDIT = '1'
cargo run -p nanatype --example snapshots -- target/crayon-audit nanatype.crayon zh-CN
```

```toml
[materials.paper]
source = "materials/paper.wgsl"
params = [0]                    # 最多八个有限浮点数；补零为两组 vec4
textures = []                   # 最多两个槽：图片路径或管线纹理输出，图片不超过 2048×2048
# uniforms = [{ pipeline = "…", output = "…" }]  # 管线 vec4 输出，排在 params 之后

[materials.pencil]
source = "materials/pencil.wgsl"

[dialogue.box]
material = "paper"              # 背景填色材质
# border_material = "paper"     # 独立边框材质

[dialogue.text]
material = "pencil"

[history.bubble]
material = "paper"

[history.text]
material = "pencil"
```

形状的公共字段 `material`、`border_material` 也可用于名牌、面板及普通几何装饰。当前材质适配普通矩形、圆角矩形和 polygon 裁剪；使用 contour/motif 的自定义路径绘制保持原样。表格按名称合并，文件引用随复制和导出完整打包。总共最多十六个材质定义，材质纹理解码总量上限 32 MiB；源码、文件路径与计算复杂度沿用皮肤 shader 的受限校验。

### 声明式处理管线

仅供 Shader 使用的数据由宿主的已注册处理器转换，不运行脚本。数据在 `package.toml` 以 `[data.<id>]` 声明（见[统一包整体设计](package-design.md)）；`skin.toml` 的 `[pipelines.<名称>]` 选择处理器 `processor` 及版本 `version`，在 `inputs` 中把每个输入绑定到数据引用 `{ data = "<id>" }`（依赖包写作 `pkg:<包ID>/<id>`）或另一条管线的输出 `{ pipeline = "…", output = "…" }`，`params` 只接受处理器声明的有限数值。材质的 `textures` 槽可写为 `{ pipeline = "…", output = "…" }`，`uniforms` 绑定 `vec4` 输出，依次排在静态 `params` 之后。

```toml
[pipelines.stroke_map]
processor = "text.stroke_time_map"   # 输入 nthz 笔顺数据与当前文字排版
version = 1
inputs = { strokes = { data = "strokes" } }

[materials.write]
source = "write.wgsl"
textures = [{ pipeline = "stroke_map", output = "time" }]   # 时间纹理
uniforms = [{ pipeline = "stroke_map", output = "extent" }] # material_param(0u)
```

目前注册的处理器为 `text.stroke_time_map` v1（输出 `time` 纹理与 `extent`）。管线最多 8 条、链深不超过 4，必须无环；未注册处理器或版本、缺少或多余输入、端口类型不符、参数越界、纹理槽超过 2 个、`params` 与 `uniforms` 合计超过 4 组 vec4 均拒绝加载，未被材质使用的管线给出警告。依赖文字排版的材质只能用于 `dialogue.reveal.entrance.material`；在历史记录、编辑框等没有该上下文的位置，管线纹理槽为透明占位，着色器按普通淡入回退。处理结果按数据内容哈希、材质与排版缓存，文字、字体、排版、尺寸或书写方向变化才重建，播放进度由 GPU 计算。

WGSL 只实现 `fn material(i: MaterialInput) -> vec4<f32>`，可添加纯辅助函数。`i.position` 是局部逻辑像素，`i.uv` 是归一化坐标，`i.size` 是局部尺寸；文字的局部区域为当前字形单元，`i.glyph_uv` 为其归一化坐标，形状的该值为零。`i.color.rgb` 是已解析的线性文字或形状颜色，alpha 为 1；返回非预乘线性 RGBA，alpha 作为额外覆盖。框架统一乘入原始透明度、字形/形状遮罩与裁剪，材质不能扩大绘制范围。纹理通过 `material_sample0(uv)` / `material_sample1(uv)` 采样；`material_param(0u)`、`material_param(1u)` 读取参数。

材质保持静态，不自动请求连续帧。减少动态效果时保留它；关闭高级效果时移除材质并显示静态框体和普通字体。编译失败或资源不可用时回退到基础样式。显式文字颜色、对比描边、打字机和已有文字动效仍有效；贴图和彩色 emoji 不套用文字材质。

蜡笔画的静态框体由生产材质适配器生成，可复现：

```powershell
cargo run -p nanatype --example material_artwork -- crates/skin/builtin/crayon/paper.wgsl crates/skin/builtin/crayon/still.png 860 230
cargo run -p nanatype --example material_artwork -- crates/skin/builtin/crayon/paper.wgsl crates/skin/builtin/crayon/bubble.png 320 108 1
```

## 文字效果与对比度

- **发光**：文字的 `[shadow=颜色,0,0,模糊]`（无偏移即发光）画在亮色框上时，透明度最多 55%、模糊至少 10px，看起来是光而不是一团脏影。工具栏插入的发光默认使用皮肤的 `accent`。
- **对比保护**（`effects.contrast_guard`）：自带颜色的一段文字与 `dialogue.box.color`（历史记录里为 `history.bubble.color`）对比低于该值时，在其下方加 1.5px 描边，颜色取皮肤文字、框线中离这段文字最远的那个墨色（pixel 为 `#0f380f`）。已有描边的文字不变；框色透明度低于 50% 时不判断。内置的亮色皮肤、pixel 与 terminal 默认为 3.0，其余为 0（关闭）。
- **皮肤的文字阴影**：`dialogue.text.shadow` 是有色发光（如 terminal 的绿色、night 的蓝色）时，自带颜色的文字改用自己的颜色发光，不会再套上皮肤的绿光；黑色等中性投影保持不变。
- 以上只作用于展示框、历史记录与皮肤预览；输入框里的文字始终按原样显示，以便原样保存。

## 颜色、渐变与阴影

颜色写作 `#rgb`、`#rgba`、`#rrggbb` 或 `#rrggbbaa`。上面新增的字段（渐变色标、`shadows`、尾巴、装饰、名牌边框、历史名字胶囊、头像圆环）还可以写颜色角色，跟随皮肤里的对应颜色，也会跟随用户的个性化设置：

| 角色 | 对应 |
|---|---|
| `surface` | `design_system.palette.surface` |
| `border` | `design_system.palette.border` |
| `accent` | `design_system.palette.accent` |
| `text` | `design_system.palette.text` |
| `name` | `dialogue.nameplate.color` |
| `name_text` | `dialogue.nameplate.text_color` |

框体、名牌、历史面板、历史气泡（`[history.bubble]`）和装饰支持可选 `contour`，历史名字胶囊也可在 `name_plate` 中写 `contour`。预设有 `rounded`（平滑圆角与连续曲线尾巴）、`orbit`（偏心圆角）、`hud`（仪表切角）、`parchment`（纸边）、`cinema`（宽幅切角）、`rpg`（阶梯框）、`slant`（斜切）、`cloud`（云朵）、`chat`（评论气泡）、`comic`（漫画分镜）、`terminal`（机壳）、`pixel`（像素凹槽）、`sakura`（花瓣边缘）、`ink`（不规则纸张）、`ribbon`（丝带）、`seal`（印章）。不写时保持原来的矩形、圆角和分边边框。异形框体的填充、描边与阴影共用同一路径；`dialogue.tail` 的位置、宽度、长度与倾斜会合入轮廓，尾巴共用框体填充与阴影，`tail.color` / `tail.shadow` 仅用于原来的独立三角尾巴。内容区域仍是矩形，轮廓不裁剪正文；在较小的历史气泡与名牌上，边缘起伏自动减小。

装饰可选 `motif`：`orbit`（轨道弧线）、`sparkle`（曲线星芒）、`blossom`（五瓣缺口樱花）、`petal`（花瓣）、`flourish`（卷叶）、`rays`（放射线）、`halftone`（网点）、`fold`（折角）、`circuit`（电路线）。图形使用装饰已有的颜色、渐变和边框色。装饰也可用 `image` 引用包内 PNG、JPEG、WebP 或 GIF，按原始比例完整显示在 `size` 中；图片沿用 `opacity`、`rotate` 和动效，成功加载时覆盖该装饰的填充、渐变、`motif`、`contour` 和 `polygon`。图片随皮肤导出，继承皮肤也可直接使用原图。其余表面的优先级为可用的九宫格贴图、`motif`、`contour`、原有矩形／`polygon`；图片皮肤沿用原有绘制。预览、缩略图、历史和展示共用 Surface 表面绘制与 Painter，不加载外部脚本或 SVG。自定义轮廓和图形也遵循已有 `rotate`、`opacity`、装饰层级与颜色角色。

装饰可选 `motion = { kind, period_s, amplitude, phase }`：`kind` 为 `float`（上下漂浮，`amplitude` 为像素，0–32）或 `breathe`（透明度呼吸，`amplitude` 为最多降低的透明度比例，0–1）。周期 `period_s` 为 0.5–120 秒；`phase` 为 0–1 的周期偏移。默认值为 `float`、6 秒、0.1px、0；不写 `motion` 时完全静止。推荐漂浮不超过 2px、呼吸不超过 0.15、周期至少 5 秒。运动叠加原来的旋转和透明度，只改变绘制，不改变布局或换行。仅展示框播放；编辑区、历史、皮肤预览和缩略图使用原始姿态。应用启用减少动态效果时也使用原始姿态。空展示框不因装饰持续请求帧；隐藏窗口仍有 OBS 输出时照常绘制。

渐变 `gradient = { kind, angle, center, circle, stops }`：`kind` 为 `linear`（默认，`angle` 与 CSS 相同，0 = 向上，90 = 向右，默认 180）或 `radial`（`center` 为百分比，默认 `[50, 50]`）；`stops` 为 2–8 个 `[位置 0–1, 颜色]`，位置不能递减。渐变不能画在边框上，需要渐变边框时可用一个 `layer = "below"`、`inset` 为负值的装饰垫在框下。

每个框最多支持 4 层统一 `shadows`（外阴影、外发光用 `dx = 0, dy = 0, blur > 0`，内框/内阴影用 `inset = true`）。

在设置里覆盖「展示框颜色」会关闭框的渐变，覆盖「名牌颜色」会关闭名牌的渐变，以便所选颜色可见。

## 字体

NanaUI 一次只用一个字体名，NanaType 会从 `families` 里挑第一个已安装的放在最前；都没装时使用系统默认字体。皮肤里随附的 `file` 字体总是优先。

`file = "builtin:fonts/X.ttf"` 引用随程序分发的字体（`crates/skin/fonts/`，见 [fonts.md](fonts.md)），内置皮肤靠它带字体，用户皮肤也可以引用。只在选中皮肤时注册，几个角色或几套皮肤共用同一个字体时只注册一次。本版本没有带这个字体时不报错，直接回落到 `families`。皮肤库只在 `families` 里没有一个可用字体（已安装，或是 NanaUI 自带的 Noto Sans SC），而且也没有随附可用的字体文件时，才给皮肤标上「替代字体」。

现在随附的内置字体（版本、来源与 SHA-256 见 [fonts.md](fonts.md)）：

| 引用 | 字体 | 版本 | 大小 | 用到它的内置皮肤 |
| --- | --- | --- | --- | --- |
| `builtin:fonts/FusionPixel12pxProportionalSC.ttf` | Fusion Pixel 12px Proportional 简体（GB2312 子集） | 2026.09.25 | 1.39 MiB | `pixel`、`rpg` |
| `builtin:fonts/LXGWWenKai-Regular.ttf` | 霞鹜文楷 Regular（3,755 常用字子集） | 1.522 | 2.04 MiB | `ink`、`crayon` |

`echo_*` 不带字体文件，`families` 末尾是 NanaUI 自带的 `"Noto Sans SC"`。

## 校验规则

导入时以下任何一项不满足都会拒绝整个皮肤，并显示具体字段：

- `schema` 比当前程序新，或 `min_app` 高于当前版本；
- `id` 不合法，或与内置皮肤重名；
- 路径越界（`..`、绝对路径、盘符）或文件缺失；
- 单个文件超过 64 MiB，或整个皮肤超过 256 MiB；
- 图片不是 PNG / JPEG / WebP / GIF，边长超过 8192，或九宫格切片超出图片；
- 字体无法解析；音效不是 WAV / OGG / FLAC / MP3；
- 颜色或数值不合法（如字号不在 4–400）；
- 渐变色标不是 2–8 个或位置递减；圆角不在 0–2000、边框不在 0–64；阴影超过 4 层；
- `[history.event]` 及各类别的 `icon` 超过 8 个字，`padding` 不在 0–1024、`opacity` 不在 0–1、`text_scale` 不在 0.3–3；
- 装饰超过 16 个、多边形不是 3–8 点、文字超过 8 个字；尾巴、`continue` 的帧数和速度超出范围；`margin` 占满了区域；
- 参数声明、预设或 `{ param = … }` 占位不合法，或参数可取的某个值（范围两端、每个选项、最长文本、每个预设）会让它填入的字段越界（见[皮肤参数](#皮肤参数)）。

`tags` 不合规只会提示。

清单中不认识的字段会提示并忽略；制作皮肤时应清理这些字段。

## 皮肤参数

皮肤可以声明一组参数，用户在 设置 › 皮肤 › 预览 中调整。参数值保存在这套皮肤的个人配置里，不修改皮肤文件；「恢复皮肤默认」会一并清空，「默认」预设也会回到默认值。一个参数可以填入宿主绘制的字段，也可以绑定到着色器，或两者兼有。

```toml
[param_groups.ears]
name = { zh-CN = "耳朵", en-US = "Ears" }
order = 1                                   # 分组与参数都按 order、再按 id 排列

[params.fur]
type = "color"                              # number | color | bool | enum | text
group = "ears"
name = { zh-CN = "毛色", en-US = "Fur" }
default = "#fff7ec"
# alpha = true                              # 允许半透明；默认必须不透明

[params.ear_height]
type = "number"
default = 36
min = 16
max = 80
step = 1
unit = "px"                                 # 显示单位；"%" 表示把 0–1 的值显示为百分比

[params.motion]
type = "enum"
default = "cat"
options = [{ id = "cat", name = { zh-CN = "猫" } }, { id = "fox", name = { zh-CN = "狐" } }]

[params.sign]
type = "text"
default = "喵"
max_len = 4                                 # 1–64 个字形簇；allow_empty = true 允许留空

[presets.red_fox]
name = { zh-CN = "赤狐" }
values = { fur = "#fff3e6", motion = "fox" } # 未列出的参数取默认值

[[param_checks]]                            # 只提示，不拒绝
foreground = "text"                         # 颜色参数，或颜色角色 box、border、accent、text、name、name_text
background = "fur"
min = 4.5

[dialogue.box]
color = { param = "fur" }                   # 任意字段都可以写成占位
```

**占位**：`{ param = "<id>" }` 必须是整个值，不能再带别的键。加载时先代入默认值，再按普通清单校验；用户的值之后写入相同位置。占位不能出现在 `fonts`、`sounds`、`pipelines`、`materials` 之下，不能出现在 `shaders` 中除 `params`、`intensity` 以外的位置，不能出现在 `dialogue.responsive.rules` 之下，也不能出现在 `image`、`file`、`source`、`textures`、`families`、`font_family` 字段中，因此参数不会改变皮肤读取的文件。写在 `[dialogue]` 里的占位会随响应式布局一起展开。整数字段只能填入范围和步长都是整数的数值参数。

**校验**：
- 参数 id、分组 id、预设 id 和选项 id 都由 1–32 个 a-z、0-9、`_` 组成；
- 数量上限：参数最多 64 个，分组最多 16 个，预设最多 32 个，检查最多 16 条；
- number 需要有限的 `min` < `max`，`step` 大于 0 且不超过范围，默认值落在步进网格上；
- enum 有 1–16 个不重复的选项，默认值是其中之一；
- text 不允许换行和控制字符；
- 预设中的每个值都要符合对应参数的规则；
- 加载时还会把每个参数的两端、每个选项、最长文本和每个预设分别代入清单再校验一遍：比如文本参数绑定到装饰 `text`（最多 8 个字）时，`max_len` 不能超过 8。

只声明却未使用的参数会给出提示。

**存储与回退**：
- 个人配置只保存与默认值不同的值，读取时宽松处理：不是布尔、有限数字或字符串的值直接丢弃，不会让设置文件失效。
- 应用皮肤时，不再符合参数规则的值回到默认值，并提示一次；保存的值保持不变，因为热重载后它可能重新有效。
- 一组值让皮肤校验失败时，整套参数都忽略，并给出提示。
- 旧的全局颜色覆盖仍然优先于参数。

**界面**：设置页按参数类型生成控件：

| 类型 | 控件 |
|---|---|
| number | 滑块，带读数 |
| color | 取色器，加十六进制输入框 |
| bool | 开关 |
| enum | 不超过四个短选项时用分段控件，否则用下拉框 |
| text | 文本框 |

输入无法解析时，字段内显示原因，预览保留上一个有效值，保存时只写入有效值。预设显示为一排标签，当前取值恰好等于某个预设时高亮它。没有通过 `param_checks` 的颜色组合会以提示的形式列出。

**继承与导出**：`[params.<id>]`、`[param_groups.<id>]`、`[presets.<id>]` 按 id 深合并，子皮肤可以改默认值、范围和名称；`param_checks` 与 `bindings` 是数组，整体替换。导出和独立清单会保留占位。「复制为可编辑」会把当前的参数值写成副本中参数的默认值。

**静态画面**：

| 场景 | 显示 |
|---|---|
| 缩略图、输入窗、编辑器 | `still.png`，即默认值 |
| 展示框与设置预览，`static_fallback = true` 时 | 用当前参数运行同一程序；关闭动效时冻结在静止姿态 |

[NanaTypeSkins](https://github.com/sena-nana/NanaTypeSkins) 的 Kemomimi（兽耳）是第一套参数化皮肤：46 个参数、10 个预设，耳朵、尾巴和框体全部由同一个 SDF 程序按参数生成，拆成背层（阴影、与框体连成同一轮廓的尾巴、框面与斑纹）和前层（耳朵及其与头顶的衔接）两个 artwork。耳朵承担表情：开句竖起、换说话人时一竖、打字时警觉、等待时放松，句间按 16 秒脚本抖耳、单耳侧转倾听、随歪头一起倾斜，耳尖随动作滞后。

## 热重载

制作皮肤时，在 设置 › 皮肤 打开「文件变化时自动重载」，修改文件夹中的文件后展示框会立即更新。

皮肤目录只供静态选择器使用。内置 WGSL 在应用皮肤或播放当前预览时才校验、解码纹理，之后复用结果；刷新选择器或重新扫描目录不会重复准备内置程序。浏览未应用的皮肤仍可单独播放动效，不会修改当前皮肤。用户文件夹和导入包仍完整校验，热重载后选择器和展示使用同一次扫描结果；手动切换用户皮肤或播放其预览时重新读取文件，兼容未启用文件监听的编辑。校验失败时继续显示上一有效版本。直接使用主题库的 `load` 会重新读取用户文件，`load_scanned` 则返回最近一次扫描的快照。

包含 WGSL 的导出包仍会展开继承、携带资源，但独立清单省略与上下文默认值相同的字段。原始继承清单保持原样，`decor = []` 等显式清空操作不会被裁减。作者工具可用 `standalone_manifest` 将已解析的皮肤生成同样的独立清单，不应拿它裁剪尚未合并的子皮肤。

完整 Artwork 自己提供透明轮廓，因此其覆盖遮罩复用单个白色像素，不随尺寸或 DPI 重建。背景、边框和装饰仍使用对应的真实遮罩。预览只加载静态绘制需要的图片；活动皮肤仍可通过 `skin:` 使用包内其他图片。

内置扫描改为只生成静态目录、WGSL 按需准备并复用后，同机开发构建的测量（当时 24 套，5 次采样中位数）：

| 操作 | 优化前 ms | 优化后 ms |
| --- | ---: | ---: |
| 冷目录扫描 | 1151.23 | 24.53 |
| 全部皮肤重复加载 | 1301.739 | 0.004 |
| 已物化选择器刷新 | 1121.494 | 0.063 |
| 重新扫描内置目录 | 1157.951 | 0.029 |

稳定帧没有文字整形或布局更新；相对静态基线，单输出 WGSL 每帧只增加 176 字节参数上传。独立清单省略默认值后，24 套总量由 113,900 字节降至 62,439 字节，逐套往返得到相同的 Skin。用 `cargo run -p nanatype --example skin_load_perf -- <输出.json>` 与 `gpu_perf` 复测。

## 文字组合动效与对话框扫光

`[wave][rainbow]文字[/rainbow][/wave]` 可以组合逐字效果，位移相加、缩放与透明度相乘。新增 `[pulse]` 脉动缩放和 `[flicker]` 闪烁，同样支持 `amp` / `speed`。皮肤默认参数：`effects.pulse_amount`（默认 0.12，0–2）、`effects.pulse_period_s`（默认 1 秒，0.05–3600）、`effects.flicker_amount`（默认 1，0–1）和 `effects.flicker_hz`（默认 8，0–60）。减少动态效果时关闭持续动效；只有节奏或入场设置的文字在揭示完成后停止刷新。

`dialogue.sweep` 在框体表面、正文下方绘制局部扫光，默认关闭。`dialogue.sweep.enabled` 开启；`dialogue.sweep.color` 是光的颜色；`dialogue.sweep.intensity` 为 0–1；`dialogue.sweep.period_s` 为 0.1–3600 秒。示例：

```toml
[dialogue.sweep]
enabled = true
color = "#ffffff"
intensity = 0.18
period_s = 4.0
```

编辑框、皮肤预览和减少动态效果模式显示固定光位。展示框与 OBS 输出共享相同效果和透明度。扫光按框体轮廓、圆角、渐变透明度和九宫格图片透明度裁切；静态遮罩随尺寸或皮肤变化更新，动画帧只更新时间参数。

## 文字过渡遮罩

`dialogue.reveal.entrance.material` 引用 `materials`，`dialogue.reveal.entrance.scope` 为 `glyph`（默认）或 `text`；`kind` 为原生回退，`ms` 为每字时长。
`dialogue.reveal.exit` 为可选退场表：`material`、`scope`（默认 `text`）、`ms`。它让清空、换句与翻页先退场再开始下一段。

「机器学习」使用可选的字符替换特效，仅改变展示绘制，编辑器、历史记录及传输内容保留原文。乱码在原字位中变化，不改变换行。实时镜像编辑保留未修改字符的时间；关闭高级动效或启用减少动态时跳过特效。

```toml
[dialogue.reveal]
entrance = { kind = "fade", ms = 185 } # 140ms 乱码 + 45ms 锁定提亮
exit = { ms = 400, scope = "text" }

[dialogue.reveal.scramble]
alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789+-=<>[]{}()/" # 1–128 个可见 ASCII 字符
interval_ms = 25
entrance_ms = 140
exit_hold_ms = 80       # 整段先同时变乱码
exit_ms = 400           # 随后在剩余 320ms 内全文随机消失
```

三个非零时长支持 1–2000ms，`exit_hold_ms` 必须短于 `exit_ms`；启用乱码时以 `scramble.exit_ms` 为退场总时长。空白保留原位，emoji 按完整字符簇处理，图片与行内头像在退场时保持原图淡出。动态预览播放一次后停止，静态缩略图显示收敛后的原文。
遮罩复用内容无关的 NanaUI `PresentationMask`，WGSL `material` 返回的 alpha 是覆盖率，RGB 不参与遮罩。`MaterialInput.progress` 为 0–1，`position`/`uv`/`size` 根据 scope 对应单字或正文视口；`target_position`、`target_size` 始终对应正文可见视口。`glyph_uv` 是文字适配层提供的字形局部坐标。
蜡笔画逐字斜擦入 180ms，正文整体擦除 320ms；两者的分割线均沿左下—右上倾斜 45°，从左上向右下推进。姓名、引用与框体保持稳定，输入编辑器不播放遮罩。关闭高级效果使用原生回退；减少动态效果保留逐字节奏但不播放擦动或等待退场。继续键可立即完成退场，再开始下一段；连续替换遵循队列策略。已有的历史记录不随正文退场擦除。
[实际 GPU 动画](crayon-typewriter.webp) · [300px 窄窗](crayon-typewriter-narrow.webp)。验收覆盖中英文、ruby、描边、彩色 emoji 与行内图片：中性遮罩与原始输出相同，擦除后无残留；遮罩更新不重新塑形、不栅格化字形、不上传图集，有限截止时间结束后停止连续帧。用 `NANATYPE_TRANSITION_AUDIT=1` 运行 `snapshots` 捕获展示框与历史的关键帧（`NANATYPE_TRANSITION_WIDTH=300`、`NANATYPE_SNAPSHOT_SCALE=2` 检查窄窗与高 DPI）；`NANATYPE_SNAPSHOT_STATIC=1` 检查减少动态效果，`NANATYPE_SNAPSHOT_MATERIALS_OFF=1` 检查关闭高级效果。


## 展示框响应式布局与竖排

`dialogue.responsive` 为可选声明；未声明的旧皮肤保持原样。声明后，客户区逻辑高度大于宽度时正文采用中文竖排（列从右向左），否则横排，正方形横排。历史和输入编辑器保持横排。设置预览先以逻辑尺寸排版，再整体等比缩小。

继承皮肤同样需要显式声明才能启用此行为：`dialogue.responsive = {}` 可直接继承基础皮肤的两套布局和资源；省略该声明的旧子皮肤继续使用自己的原有布局。

`landscape`、`portrait`、`single_line` 是布局覆盖，支持 `padding`、`box`、`nameplate`、`continue`、`portrait`（头像）、`decor`、`shader_effects`。其中 `dialogue.responsive.single_line` 仅在单行滚动（`overflow = "ticker"`）时启用——窗口模板含 `<DisplayTrack single-line>`（如内置的「单行字幕」模板 `nanatype.subtitle_line`）时，该窗口就以 ticker 溢出绘制——替代 `landscape`/`portrait`/`rules`，并始终隐藏姓名牌、头像、回复引用与 `when = "speaker"` 装饰，呈现自适应文本宽度的单行字幕条。其中 `box`、`nameplate`、`continue`、`portrait` 是局部覆盖：只写与基础展示框不同的字段，加载时深度合并到 `[dialogue]` 的同名部分（嵌套表逐字段合并）。数组不逐项合并而是整体替换，包括 `padding`、`decor`、`shader_effects` 以及各部分内部的 `shadows`、`stops`、`polygon` 等。基础中有、布局中要去掉的可选字段写进 `unset`，用点分路径列出，例如 `unset = ["box.frame", "nameplate.gradient"]`；它在合并之后执行，只作用于该布局写出的部分（可以是空表），路径不存在时给出警告。

布局只要出现某个部分（哪怕是空表 `box = {}`），匹配时就用“基础展示框 + 该布局的差异”整体替换这一部分，同时覆盖方向布局或更早规则对它的设置；未出现的部分保持前一层的结果。正文排版参数仍来自用户个性化设置。早期写法中完整写出的部分仍是合法覆盖，只是其中省略的可选字段（如 `frame`）现在沿用基础值，需要去掉时改写进 `unset`。装饰应分层使用原生边框、九宫格与独立图片，不能用一张横版整图拉伸代替竖版构图。

内置皮肤的 `skin.toml` 由 `cargo run -p nanatype-skin --example regenerate_builtin_skins` 统一生成：省略默认值，布局只保留与基础的差异，短数组写在一行；导出皮肤使用同一格式。生成后 `builtin_responsive_layouts_resolve_to_the_recorded_dialogues` 测试确认每套皮肤在各断点的解析结果不变，有意修改设计后以 `NANATYPE_BLESS=1` 重新记录。

整幅程序版画的默认横版保留原始绘制和主体专属动效；竖版、窄窗使用独立构图，主体纹饰通过锁定比例的 `decor` 或按逻辑像素绘制的图元重新安排。每个布局只保留一个主体来源，避免重复装饰。

`shaders.<id>.static_fallback = true` 表示关闭动效、关闭皮肤动态效果或减少动态效果时仍绘制同一版画，但冻结时间、揭示与事件输入，不申请持续帧；冻结画面只绘制一次并缓存复用；首次准备管线只进行有限刷新。`animated = false` 可声明完全静态的绘制（例如蜡笔画纸），它始终冻结。未声明这两个字段的第三方程序保持原行为。

动态程序可以声明画面何时变化，让展示框不再按皮肤刷新率空转：

```toml
[shaders.artwork]
active = ["line:0.6", "waiting"]  # 省略即 always
cadence = 2                       # 每秒变化次数；省略或 0 为连续
```

`active` 列出需要帧的条件：`always`、`typing`（正文仍在揭示）、`waiting`（等待继续）、`line:<秒>`／`speaker:<秒>`（新台词或换人后的若干秒，0–60）。条件都不成立时宿主不申请帧，程序须保证此时画面不随时间变化；事件本身会触发一次重绘。`cadence`（0.1–60）用于步进动画：`phase` 按 1/cadence 秒取整，宿主只在下一步开始时唤醒，例如三格轮流点亮每 16 秒 12 步即 `cadence = 0.75`。事件输入不取整。校验器读取 WGSL 的输入字段：动态程序从不读取 `phase` 却未声明 `active` 时提示补上，`phase` 与事件都不读时提示改为 `animated = false`。

内置的霓虹（夜色）只在新台词后 0.6 秒闪烁，RPG 只在等待翻页时跳动箭头（`cadence = 0.5`），终端转轮与像素液晶格分别为 `cadence = 2`、`0.75`。四套在稳定画面时不再以 30／60 fps 整窗重绘。

`rules` 按声明顺序覆盖方向布局；`max_width`、`max_height` 默认 8192，条件同时成立才匹配。规则的 `portrait` 可以限制为竖版或横版，省略匹配两者；`layout` 为同样的布局覆盖。最多 16 条规则，阈值必须有限且位于 1–8192。

```toml
[dialogue.responsive]
landscape = { padding = [24, 40, 80, 20] }

[dialogue.responsive.portrait]
padding = [20, 24, 56, 80]
shader_effects = []
unset = ["box.frame"]              # 竖版不用横版九宫格
box = { margin = [0, 0, 0, 0] }    # 其余框体字段沿用 [dialogue.box]
nameplate = { anchor = "top_right" }

[[dialogue.responsive.rules]]
max_width = 240
portrait = true
layout = { padding = [12, 16, 48, 32], decor = [] }
```

启用响应式布局的展示框装饰可声明 `aspect_ratio`（0.01–100，物理宽高比）、`max_fraction`（相对于窗口宽高的最大占比，各 0.001–4）、`min_window`（窗口宽高任一不足便隐藏，各 0–8192）。这些约束只缩小、不放大装饰，并在定位前解析成逻辑像素。图片使用 contain，形状和九宫格拐角保持比例。极小尺寸优先正文，次要装饰可按规则隐藏。

九宫格的 `fill` 默认为 `true`，兼容已有皮肤；`fill = false` 仅绘制边缘，保留下面独立的原生底色或程序材质。蜡笔画的边缘与正文画纸因此可分别适配尺寸，而不会拉伸整张纸上的花朵。

竖排中的内嵌姓名标签仍是一个播放单位，字形使用同一字体引擎的已注册字体与回退。静态标签、图片和动态贴纸保留物理宽高比；输入编辑器和历史记录继续使用原来的标签排版。

竖排时姓名框默认站在右侧、先于第一列；设置 › 外观与播放 › 组件 › 展示框 › 高级选项的“竖排姓名框”可改为左侧，跟在最后一列之后。皮肤钉在右边缘的姓名框（如竖版布局常用的 `anchor = "top_right"`）随之钉到左边缘：锚点左右翻转，`offset` 横向取反，正文左右 `padding` 互换；其余姓名框本就排在列中，只换到另一端。

竖版与窄窗使用各皮肤的原版材质、轮廓和装饰资源：羊皮纸保留纸浆纤维与四角卷草，水墨保留宣纸、竹枝和印章，樱花保留原枝条，终端、夜色和像素保留各自状态图元。原来没有的通用花纹、侧栏和轨道不作为替代装饰；Citrus 竖版只保留底部斜切包装，不再重复横版左侧色带。极小窗口按声明选择 minimal 变体，只减少独立小物件，纹理和边框始终保留。选择皮肤时准备当前静态预览，只有显式播放才启动动效。

`[fonts.latin]` 可为拉丁文字指定独立的 `file`、`families` 和 `weight`；未指定时继续使用正文的字体与回退。

### 十四行诗文字光效

`nanatype.sonnet` 的正文逐字凝光（360ms），换句、翻页或清空时当前可见正文同步增亮并化为光尘（700ms）。历史记录保持静态。设置页的“播放特效”播放一次入场、停留与退场；停止后可再次播放。减少动态效果或关闭高级效果时取消动态光效和退场等待。

```toml
[fonts.latin]
file = "builtin:fonts/Tangerine-Bold.ttf"
families = ["Tangerine", "Segoe Script", "Noto Sans SC"]
weight = 700

[dialogue.reveal.light]
color = "#FFD593"
intensity = 1.0 # 0–2
radius = 12.0   # 1–32 logical pixels
```

`light` 是可选的有限字形光效层，配合已有逐字入场／整段退场材质使用。遮罩只改变覆盖率，辉光、短光丝与光尘由独立 GPU 层绘制。字形几何与模糊遮罩按文字布局缓存，动画帧只更新时间；没有此配置的皮肤沿用既有渲染路径。

## Schema 6：通用设计系统、表面继承与场景模板

自 Schema 6（`schema = 6`，不再兼容旧版本）起，皮肤可通过 `[design_system]` 提供通用视觉语义令牌，供所有内置场景模板（`nanatype.dialogue`、`nanatype.subtitle_line`、`nanatype.history`、`nanatype.danmaku`、`nanatype.lyrics`、`nanatype.now_playing`、`nanatype.superchat_board`、`nanatype.gift_alert`、`nanatype.goal_bar`、`nanatype.vote`、`nanatype.song_queue`、`nanatype.supporters`、`nanatype.counter`、`nanatype.countdown`、`nanatype.clock`、`nanatype.todo`、`nanatype.captions`）与第三方扩展模板共同复用；`[design_system.surfaces.*]` 支持 `inherits` 复用父表面（加载时无环展开，成环直接报错），`[dialogue.box]`、`[history.panel]` 与 `[history.bubble]` 支持通过 `surface` 对齐到对应的表面角色（如 `surface = "primary"` / `"panel"` / `"card"`），减少重复配置。

```toml
[design_system.palette]
appearance = "light"            # light | dark
accent = "#0876d0"
surface = "#fffffff2"
surface_alt = "#eef6fdf2"
surface_subtle = "#e3f0fbcc"
border = "#d7efff"
text = "#1b2f4b"
text_muted = "#5e7594"
text_on_accent = "#ffffff"
# 可选状态色：success、warning、danger

[design_system.surfaces.primary]
color = "surface"
border_color = "border"
border_width = 1.0
shadows = [{ color = "#0876d033", blur = 8.0 }]
radius = 20.0
padding = [12.0, 16.0, 12.0, 16.0]
# 同时支持 card、pill、panel、track、fill，以及 inherits、gradient、shadows、frame、material

[design_system.surfaces.panel]
inherits = "primary"
radius = 14.0

[design_system.typography.heading]
font = "name"                   # 也支持 body / caption / meta 四个标准文本角色
color = "text"
size = 18.0
line_height = 1.3
letter_spacing = 0.0
opacity = 1.0

[design_system.spacing]
xs = 4.0
sm = 8.0
md = 12.0
lg = 16.0
xl = 24.0
radius_sm = 6.0
radius_md = 12.0
radius_lg = 20.0

[design_system.motion]
entrance = "fade"
entrance_ms = 180
transition_ms = 220

# Skin Kit v1：显式声明皮肤提供的组件（省略则不隐式回退，兼容性校验会标出缺失项）
[skin.kit]
version = 1
import_from = "nanatype.base"   # 默认 "nanatype.base"，也可填写其他已安装皮肤 ID
import = [
  "nana_frame", "nana_panel", "nana_card", "nana_badge",
  "nana_progress", "nana_divider", "nana_avatar",
  "nana_header", "nana_list_item", "nana_alert", "nana_stat",
  "nana_canvas",
]

# 覆写单个 Skin Kit 组件样式（支持 surface、heading/body/meta、layout、variants、density）
[components.nana_frame.surface]
color = "surface"
border_color = "accent"
border_width = 1.5
shadows = [{ color = "#0876d044", blur = 8.0 }]
radius = 16.0

[components.nana_header.layout]
padding = [4.0, 12.0, 8.0, 0.0]
```

### Skin Kit v1（`[skin.kit]` 与 `[components.*]`）

- `[skin.kit]`：声明皮肤实现的组件契约版本（`version = 1`）、继承来源（`import_from`，默认 `"nanatype.base"`，也可引用任意已安装皮肤并支持经 `meta.base` 链合并）以及显式导入列表（`import`）。皮肤仅提供自身显式导入、覆写或继承的组件；缺少模板所需组件时，界面选择器和加载器会给出明确的兼容性提示（或由用户在叠加层设置中开启「强制使用通用模板」）。
- `[components.<name>]`：按 `snake_case` 组件名定制 12 个标准组件外观（`nana_frame`、`nana_panel`、`nana_card`、`nana_badge`、`nana_progress`、`nana_divider`、`nana_avatar`、`nana_header`、`nana_list_item`、`nana_alert`、`nana_stat`、`nana_canvas`；Schema 6 已在 `[skin.kit].import` 与 `[components.*]` 中完全移除并拒绝 `nana_dialogue` 与 `nana_log`，请改用 `[dialogue]`、`[history]` 与 `[design_system]`），支持 `surface`（含 `decor`、`frame`、`material`、`shadows`）、`heading`/`body`/`meta` 文本角色与样式、`layout`（`padding`、`gap`、`item_gap`、宽高限制）、`variants`（`default`、`muted`、`accent`、`warning`、`danger`、`subtle` 及自定义变体）和 `density`（`compact`、`normal`、`roomy`）。

### 组件装饰约定

除展示框外，其他窗口都由 Skin Kit 组件拼成。同一皮肤应共享配色、材质和母题语言，但每类组件必须有自己独立的装饰语法，避免 `Card`、`ListItem`、`Stat` 等组件只靠换色区分。平台基座会为没有显式装饰的组件补上下列结构装饰；皮肤可以用 `[components.<name>.surface].decor` 替换它：

| 组件 | 默认结构装饰 | 建议的皮肤表达 |
|---|---|---|
| `NanaFrame` | 内框线、顶边强调线、右下淡底纹 | 窗口级主视觉：外框、角饰、顶部主徽记、侧边大底纹 |
| `NanaPanel` | 内框线、左侧竖向导轨 | 内容面板语法：标题规则、底部短强调线、右下次级母题，不再重复 Frame 的顶部主徽记 |
| `NanaCard` | 顶部短强调线、右上折角 | 卡片语法：顶部或右侧强调条、折角、右上小徽记；`accent` 变体可用不同装饰 |
| `NanaBadge` | 胶囊内描边 | 标签语法：内描边、端部切口、状态角标；`accent`/`warning`/`danger` 可分别覆写 `variants.<name>.decor` |
| `NanaProgress` | 左右端点与中心刻度 | 进度语法：端点、分段刻度、游标、轨道纹理；条形和环形都支持 `surface.decor` |
| `NanaDivider` | 中心菱形结点 | 分隔语法：渐隐线、中心印章/花押、双线或短竖标 |
| `NanaAvatar` | 右上状态圆点 | 头像语法：描边环、角标、外环刻纹或小徽章 |
| `NanaHeader` | 底部短强调线 | 标题语法：下划线、侧边花押、标题前标记；避免与 Frame 顶部徽记同形 |
| `NanaListItem` | 右侧折角导向标 | 列表语法：序号、导轨、尾部箭头或行分隔；不要再继承 Card 的整块装饰 |
| `NanaAlert` | 宿主左侧状态条、右上角标 | 提示语法：内框线、状态字形、右侧底纹；`warning` 与 `danger` 可替换顶部装饰 |
| `NanaStat` | 右上菱形、左下短规则线 | 数据语法：刻度线、单位角标、数值底线；与 Card/ListItem 保持不同轮廓装饰 |
| `NanaCanvas` | 低对比内框、对角定位点 | 画布语法：取景框、四角标、网格或刻度；装饰保持低对比并退到内容后方 |

`variants.<name>.decor` 会整体替换该变体的 `surface.decor`，让同一组件的 `accent`、`warning`、`danger` 等状态不仅换色，也能换图案。组件自身的基座不会再把 `card` 的装饰原样复制给 `NanaListItem`、`NanaStat` 或 `NanaAlert`。

组件目录以 [`crates/template/component_catalogue.json`](../crates/template/component_catalogue.json) 为权威来源。v2 目录直接保存 `profiles` 的装饰配方（`decor_source`、`decor`、`variant_decor`、`variant_glyphs`）以及组件的 `name/profile/variants`；Rust 基座解析和 NanaTypeSkins 生成器都只负责解释同一份配方，不再分别维护默认视觉。以后新增组件时，需要注册枚举与渲染器，然后在目录中登记一次；选择现有 profile 的组件会自动获得校验、引用收集、变体装饰、离线审阅和皮肤生成支持。

组件会让内容自动避开装饰：每个前景装饰从所在边向内伸进多少（贴边装饰为 `offset` 加尺寸，内框线为 `inset` 加线宽，角上的记号只计向内更浅的那一条边），内容内边距就至少留出这么多再加 3 像素，窗口怎么缩放都不会压到内容。下方图层里不透明度低于 0.5 的底纹本就画在内容后面，不参与计算；按百分比定尺寸的方向也不参与。内置模板的内边距为 9–18 像素，所以内置皮肤的装饰向内都不超过 11 像素，避免挤小内容区。不透明度对图片装饰同样生效。

`app/tests/scene_visual_review.rs` 的 `skin_decor_never_paints_over_template_text` 把每个皮肤、每个模板按 0.8、1、1.4 倍尺寸各画两遍（装饰可见与隐形），逐个比对文字、头像、进度条等内容被装饰覆盖的像素；设 `NANATYPE_DECOR_OVERLAP_DIR` 会把有问题的画面标红输出。内容溢出窗口框、或窗口缩小后装饰压到内容，也都判为失败。

以下内容只属于展示框，不会出现在其他窗口：

- `[[dialogue.decor]]`、`target = "artwork"` 的着色器效果和 `[dialogue.box.frame]` 框图都按展示框的内边距、名牌和立绘排布，不会从 `[dialogue]` 自动带到 `design_system.surfaces.primary`；组件也不绘制 `target = "artwork"` 的着色器和 `when = "speaker"` 的装饰。需要在其他窗口复用框图时，在 `[design_system.surfaces.primary.frame]` 里显式写出。
- 写在 `<NanaBadge>` 里的文字（如投票倒计时）若未指定颜色，沿用徽章自己的文字样式，不会因为底板换色而看不清。

### Vue SFC 场景模板（`templates/*.vue`）

皮肤包或独立模板包（`capabilities = ["template"]`）均以 `templates/<name>.vue` 单文件组件编写模板：`<script setup>` 通过 `defineMeta`、`defineParams`、`definePresets` 声明元数据与参数，`<template>` 使用 `<NanaFrame>`、`<NanaPanel>`、`<NanaHeader>`、`<Col>`、`<Row>`、`<Text>`、`<Img>`、`v-if` / `v-for` 与 `{{ expr }}` 绑定，`defineMeta({ fit: "scale" })` 让模板在窗口小于 `default_size` 时按设计尺寸排版、再按宽高最小比例整体等比缩小（封面、头像与文字一起缩），适合正在播放、礼物感谢这类固定构图的卡片；默认 `fit: "reflow"` 按实际空间重新排版，适合列表类窗口（显示的条目随之变少），`defineMeta({ overrides: "nanatype.now_playing" })` 可覆写内置标准模板（皮肤覆写需包含原模板全部必需参数），`<style scoped>` 声明布局与排版规则。

### 所有直播窗口都由场景模板绘制

展示、歌词、历史记录、弹幕窗口以及自定义场景窗口都只走一条路径：解析出一个模板后交给场景引擎绘制，不再按窗口区分新旧渲染器。各窗口未选择模板时使用标准模板：

| 窗口 | 标准模板 |
|---|---|
| 展示 | `nanatype.dialogue` |
| 歌词 | `nanatype.dialogue`（经典字幕框）；设置里可改选 `nanatype.now_playing`、`nanatype.lyrics`，写入 `overlays.lyrics.template` |
| 历史记录 | `nanatype.history` |
| 弹幕 | `nanatype.danmaku` |

选中的模板不存在时（例如模板包已卸载）回退到标准模板。皮肤不声明这三个标准模板时，加载器会生成按皮肤尺寸的同名模板，对话框与消息记录都由下面的部件逐个拼成，因此 `[dialogue]`、`[history]` 中的每一项设置都会原样生效。

对话框部件都取自同一句台词与皮肤的 `[dialogue]`（含用户个性化），按子节点顺序从下往上叠放：

| 标签 | 内容 |
|---|---|
| `<DialogueFrame>` | 对话框外框：overscan 与 `margin`、宽度比例与单行约束、入场退场与震动、未锁定时的占位框，并测量窗口尺寸。其他部件都必须在它里面，一个模板最多一个。 |
| `<DialogueSurface>` | 框体本身（填充、描边、边框图、材质、轮廓、阴影或着色器画框），子节点画在框内，着色器出错提示盖在最上。 |
| `<DialogueContent>` | 框内按 `padding` 排列的文字栏，竖排时从右向左。 |
| `<DialogueText>` | 台词：逐字显示、入场退场、演出效果与溢出（滚动、分页、单行滚动）。 |
| `<DialogueReply>` | 台词回复的弹幕引用（`[dialogue.reply]`）。 |
| `<DialogueNameplate>` | 名牌。`placement = "anchored"`（默认，按皮肤锚点贴在框上）、`"column_start"` / `"column_end"`（竖排名牌排进文字栏首／尾）。 |
| `<DialoguePortrait>` | 立绘。 |
| `<DialogueDecor>` | 静态装饰，`layer = "below"` 或 `"above"`。 |
| `<DialogueShaders>` | 着色器层及其绘制的装饰，`layer = "below"` 或 `"above"`。 |
| `<DialogueTail>` | 尾巴：`layer = "below"` 为尾巴阴影，`"above"` 为尾巴。 |
| `<DialogueContinue>` | 等待下一句的继续提示。 |
| `<DialogueSweep>` | 扫过框体的光。 |

标准树（即 `nanatype.dialogue`）写成模板是：

```vue
<template>
  <DialogueFrame>
    <DialogueDecor layer="below" />
    <DialogueTail layer="below" />
    <DialogueShaders layer="below" />
    <DialogueSurface>
      <DialogueSweep />
      <DialogueShaders layer="above" />
      <DialogueContent>
        <DialogueNameplate placement="column_start" />
        <DialogueReply />
        <DialogueText />
        <DialogueNameplate placement="column_end" />
      </DialogueContent>
    </DialogueSurface>
    <DialogueTail />
    <DialogueDecor />
    <DialoguePortrait />
    <DialogueNameplate />
    <DialogueContinue />
  </DialogueFrame>
</template>
```

`layer` 省略时为 `above`，`placement` 省略时为 `anchored`。标签也可写成 `dialogue-frame` 这样的短横线形式。省略某个部件即不画它；调换顺序会改变叠放次序。覆盖类部件（装饰、着色器、尾巴、立绘、锚定名牌、继续提示、扫光）铺满所在的框；给它们设置 `layout` 或 `when` 时会多包一层同样铺满的容器。

消息记录部件取自同一份记录与皮肤的 `[history]`：

| 标签 | 内容 |
|---|---|
| `<LogFrame>` | 消息记录外框：`margin`、窗口尺寸上报、未锁定时的占位框。`feed = "history"`（默认）或 `"danmaku"` 选择数据源。其他 `log_*` 部件都必须在它里面，一个模板最多一个。 |
| `<LogPanel>` | 面板（`[history.panel]`），子节点画在面板内。 |
| `<LogDecor>` | 静态装饰，`layer = "below"` 或 `"above"`，窗口矮时随之缩小。 |
| `<LogTitle>` | 标题栏（`[history.title]`），窗口矮时隐藏。 |
| `<LogList>` | 消息行：头像、昵称、时间、气泡、引用、礼物／SC／上舰事件、入场与淡出、同一说话人合并与滚动，占满面板剩余高度。 |
| `<LogSearch>` | 未锁定时角落的搜索按钮，展开为搜索框；省略即不提供搜索。 |

标准树（`nanatype.history`；`nanatype.danmaku` 只多一个 `feed="danmaku"`）：

```vue
<template>
  <LogFrame>
    <LogPanel>
      <LogDecor layer="below" />
      <LogTitle />
      <LogList />
      <LogDecor layer="above" />
    </LogPanel>
    <LogSearch />
  </LogFrame>
</template>
```

`<LogList>` 的每一行也由部件拼成。在 `<LogList>` 里按行的种类各写一棵 `<LogRow kind="…">`：`stacked`（普通聊天与主播台词）、`inline`（`[history] layout = "inline"` 且窗口够宽时）、`card`（礼物、SC、上舰卡片）、`notice`（通知行）。省略的种类使用标准树。每棵树的根 `<LogRow>` 是（头像槽与内容横排，按用户设置随时间淡出），其中只能放下面两种部件，且不接受 `when`：

- `<LogRowField field="…">`，`field` 为 `avatar`（头像；同一说话人的后续行只留占位）、`name`、`role`（主播／观众）、`time`、`reply`（引用的弹幕）、`text`（正文，含逐字显示与贴纸）、`icon`（事件图标）、`badge`（金额）。用户设置或本行内容不需要时自动省略。
- `<LogRowSection section="…">`，`section` 决定排布：`bubble`（气泡或事件卡片底板）、`entry`（堆叠行的纵列）、`header`（名字、身份、时间一行，窄窗换行）、`quoted`（引用叠在气泡上方）、`marks`（图标、金额与正文并排）、`inline`、`inline_quote`、`inline_line`（内联行的引用行与同基线主行）、`fill`（占满剩余宽度）、`card_inner`、`card_text`、`card_head`（卡片布局）、`notice_line`（通知单行）。

标准树：

```text
stacked: log_row[ avatar, entry[ header[name, role, time], quoted[ reply, bubble[ marks[icon, badge, text] ] ] ] ]
inline:  log_row[ avatar, inline[ inline_quote[reply], inline_line[ name, fill[ bubble[ marks[icon, badge, text] ] ], time ] ] ]
card:    log_row[ bubble[ card_inner[ avatar, card_text[ card_head[icon, name, fill, badge, time], text ] ] ] ]
notice:  log_row[ bubble[ notice_line[ icon, name, fill[text], badge ] ] ]
```

例如去掉 `stacked` 里的 `header` 即得到只有头像和气泡的聊天行；把 `time` 移到 `quoted` 之后即把时间放在气泡下方。


对话框部件与消息记录部件都可以与其他原语组合，例如在框内文字栏里加一个徽章；它们不能放在 `<List>` 的条目里。`<DialogueFrame>` 按皮肤 `[dialogue]` 的 `overscan` 自行留边，所以标准模板的 `overscan` 为 0；自定义模板若再设 `overscan`，两者会叠加。

### 模板里的装饰、着色器与插件组件

三个标签把皮肤与插件的能力直接放进任何模板：

```vue
<Decor image="star.png" anchor="top_right" offset="[4, -6]" opacity="0.5" layer="below" />
<Shader shader="aurora" target="background" active="typing, line:1.5" :texture0="media.cover" />
<Component plugin="demo.counter" name="badge" />
```

- `<Decor>`：一个装饰，属性与 `[[dialogue.decor]]` 的键相同（数组、表写成 `offset="[4, -6]"` 这样的 TOML 值）。
- `<Shader>`：一个受限 WGSL 效果，属性与 `[[dialogue.shader_effects]]` 相同；`active` 列出何时运行（逗号分隔），`:texture0` / `:texture1` 把数据绑定（如专辑封面）接到对应纹理槽。
- `<Component>`：挂载已启用插件 `plugin` 导出的组件 `name`；插件未启用时不画。

### 让用户调整模板：`defineParams` 与动态属性绑定

模板可以在 `<script setup>` 中使用 `defineParams({ ... })`（支持 `number` / `color` / `bool` / `enum` / `text`，可用 `order`、`group`、`definePresets` 排序分组），用户在「设置 → 外观与播放 → 组件」里打开这个自定义场景的页面调整模板参数，改动立即保存到这个场景。除了在文本插值和 `v-if` 条件里读取 `param.<id>`，外观与布局属性（如 `:size="param.size"`、`:gap="param.gap"`、`speed`、`reverse`、`max-items` 等）也会编译为强类型的 `TypedParamBinding` 绑定点：

```vue
<script setup>
defineParams({
  size: { type: "number", default: 30, min: 16, max: 72, name: { "zh-CN": "字号", "en-US": "Text size" } },
});
</script>

<template>
  <Text :size="param.size">{{ stream.caption.text }}</Text>
</template>
```

- 数值会被钳制到参数的 `min`–`max`；`min`/`max`/`step` 都是整数时按整数代入（如 `max-items`）。
- 加载与编译时会把每个绑定点代入参数的整个取值范围（最小、最大、每个枚举项、真/假）校验一遍，任何取值会让模板非法都会报错，而不是等用户调到那个值才出问题。
- 决定结构与数据来源的属性（如 `v-if`、`:src`、`bind`、`shader`、`id`）只能引用数据绑定或条件表达式。

### 横向滚动：`<Marquee>` 与横向 `<List>`

`<Marquee>` 把子节点排成一行；比自身宽时无限向左（`reverse` 向右）滚动，首尾之间留 `gap` 像素并无缝衔接，放得下或系统开启「减少动态效果」时静止。`speed` 为每秒像素数（0–2000，0 为静止），`gap` 默认 48。`<List>` 的 `direction="row"` 让列表项横向排列，放进 `<Marquee>` 即成跑马灯；内置的 `nanatype.ticker`（支持者跑马灯）就是这样做的：

```vue
<Marquee :speed="param.speed" :reverse="param.rightward" gap="64">
  <template v-for="item in chat.supporters" :key="item.id" direction="row" gap="28">
    <Text>{{ item.user }} {{ item.amount }}</Text>
  </template>
</Marquee>
```

- 宿主数据命名空间：`dialogue.*`、`media.*`、`lyrics.*`、`history.*`、`chat.*`、`clock.*`、`stream.*`、`param.*`、`overlay.*`、`state.*`，以及跨包只读脚本绑定 `plugin.<pkg>.<key>`（支持带点包 ID 如 `plugin.example.counter.count` 与 `v-for="item in plugin.<pkg>.<list>"`）。

### 直播数据绑定：`chat.*`、`clock.*` 与 `plugin.*`

自定义叠加层的模板除了 `dialogue.*`、`media.*`、`lyrics.*`，还能读取直播间数据、时钟以及其他已启用脚本插件导出的只读状态 `plugin.<pkg>.<key>`。总额与计数从本次启动 NanaType 或上次在「设置 → 悬浮窗 → 本场直播统计」清零起累计，不随聊天缓冲裁剪而减少；免费礼物（银瓜子）不计入，自己发出又回显的台词也不计为弹幕。

| 绑定 | 类型 | 含义 |
| --- | --- | --- |
| `chat.superchats` | 列表 | 仍在置顶期内的醒目留言，最新在前；到期（¥30 一分钟 … ¥2000 两小时）或被房管撤下后移除 |
| `chat.supporters` | 列表 | 最近 20 条付费事件（醒目留言、付费礼物、上舰、Twitch Bits），最新在前 |
| `chat.messages` | 列表 | 最近 20 条观众弹幕，最新在前 |
| `chat.gift.*`、`chat.member.*`、`chat.superchat.*`、`chat.latest.*` | 同列表项字段 | 最近一次付费礼物 / 上舰 / 醒目留言 / 任意付费事件；`.fresh` 在事件后 8 秒内为真，适合做感谢弹窗 |
| `chat.superchat_count`、`chat.gift_count`、`chat.member_count`、`chat.message_count` | 数字 | 本场次数 |
| `chat.superchat_total`、`chat.gift_total`、`chat.member_total`、`chat.revenue_total` | 数字 | 本场金额（元） |
| `chat.has_superchats`、`chat.has_supporters`、`chat.has_messages`、`chat.has_gift`、`chat.has_member`、`chat.has_superchat`、`chat.has_latest` | 布尔 | 是否有内容 |
| `chat.vote.options` | 列表 | 当前或上一次弹幕投票的选项；`item.index`（从 1 开始）、`label`、`count`、`share`（0–1，可绑进度条）、`leading`（唯一领先时为真） |
| `chat.vote.active`、`chat.vote.open`、`chat.vote.closed`、`chat.vote.has_timer`、`chat.vote.has_leader` | 布尔 | 有投票 / 进行中 / 已结束 / 有倒计时 / 有唯一领先项 |
| `chat.vote.title`、`chat.vote.leader` | 文本 | 投票标题、领先选项 |
| `chat.vote.total`、`chat.vote.remaining_ms`、`chat.vote.option_count` | 数字 | 总票数、剩余毫秒（配合 `\|mm:ss`）、选项数 |
| `chat.songs` | 列表 | 排队中的点歌，先到先播；`item.index`、`song`、`user`、`avatar`、`has_avatar` |
| `chat.now_song.song`、`chat.now_song.user`、`chat.now_song.avatar` | 文本 / 图片 | 正在播放的点歌 |
| `chat.song_count`、`chat.has_songs`、`chat.has_now_song` | 数字 / 布尔 | 队列长度与状态 |
| `chat.keywords` | 列表 | 弹幕关键词计数；`item.index`、`word`、`count`、`share`（占全部关键词命中的比例）、`leading` |
| `chat.has_keywords`、`chat.keyword_total` | 布尔 / 数字 | 是否设置了关键词、命中总数 |
| `stream.counter.label`、`stream.counter.value`、`stream.counter.has_label` | 文本 / 数字 / 布尔 | 主播手动计数器（如死亡次数） |
| `stream.countdown.label`、`stream.countdown.remaining_ms`、`stream.countdown.total_ms`、`stream.countdown.progress` | 文本 / 数字 / 进度 | 倒计时；`progress` 从 1 走到 0 |
| `stream.countdown.active`、`running`、`paused`、`done`、`has_label` | 布尔 | 已开始 / 进行中 / 暂停 / 时间到 / 有名称 |
| `stream.todos` | 列表 | 待办清单；`item.index`、`text`、`done` |
| `stream.has_todos`、`stream.todo_count`、`stream.todo_done`、`stream.todo_progress` | 布尔 / 数字 / 进度 | 清单状态与完成比例 |
| `stream.caption.text`、`stream.caption.active`、`stream.caption.partial` | 文本 / 布尔 | 语音输入的实时字幕；`partial` 为仍在识别 |
| `stream.obs.connected`、`stream.obs.scene` | 布尔 / 文本 | OBS 连接状态与当前节目场景名 |
| `clock.time`、`clock.time_seconds`、`clock.date` | 文本 | 本地时间 `21:05`、`21:05:09`、`2026-12-10` |
| `clock.hour`、`clock.minute`、`clock.second`、`clock.weekday` | 数字 | 星期按 ISO：1 为周一，7 为周日 |
| `clock.session_ms` | 数字 | NanaType 已运行的毫秒数，配合 `{clock.session_ms\|mm:ss}` 显示开播计时 |

`chat.*` 列表的 `item.*` 字段：`user`、`avatar`（图片）、`has_avatar`、`text`、`has_text`、`kind`（`superchat` / `gift` / `member` / `paid` / `message`）、`platform`、`amount`（现成标签，如 `¥30`、`小心心 ×10`、`1月`、`100 Bits`）、`gift`、`num`、`price`（元）、`tier`（醒目留言色阶 1–6）、`guard`（1 总督、2 提督、3 舰长）、`remaining_ms` 与 `remaining`（醒目留言剩余置顶时间，1→0，可直接绑定进度条）、`fresh`。

弹幕投票与点歌在「设置 → 弹幕与历史 → 互动」里配置和操作：填好标题和选项（用 `/` 分隔，最多 9 个）后点「开始投票」，观众发送序号（`1`、`２`、`#3`）或选项文字即可投票，每人一票、改投以最后一次为准；设了时长会自动结束。开启点歌后，以关键词开头的弹幕（默认「点歌 歌名」）进入队列，同名歌曲不重复，每人排队数与队列上限可调；主播点「播放下一首」把队首移到 `chat.now_song`。观众发送取消关键词（默认「取消点歌」）可撤回自己最近点的一首。清零本场统计不会影响投票和点歌队列，但会把关键词计数归零。

同一页还有计数器、弹幕关键词、倒计时、待办清单和字幕停留时间；计数器、待办与倒计时长度会保存在设置里。「快捷键 → 直播互动」可以绑定开始/结束投票、下一首、开始/暂停倒计时和计数器 ±1。

`stream.obs.scene` 可以让组件只在某个 OBS 场景出现，例如 `when = "stream.obs.scene == 聊天"`；需要先在「直播 › OBS 与输出」里连上 OBS。

上舰的 `amount` 是 `舰长`、`提督 ×3月` 这样的标签。进度条除了固定的 `max`，还可以用 `max_bind` 从绑定读取上限，例如 `max_bind = "param.goal"`。

内置的 `nanatype.superchat_board`（醒目留言板）、`nanatype.gift_alert`（礼物感谢弹窗）和 `nanatype.goal_bar`（目标进度条）、`nanatype.vote`（弹幕投票）和 `nanatype.song_queue`（点歌队列）、`nanatype.supporters`（最近支持）、`nanatype.counter`（计数器）、`nanatype.countdown`（倒计时）、`nanatype.clock`（时钟）、`nanatype.todo`（待办清单）和 `nanatype.captions`（语音字幕）都是用这些绑定写成的，源码在 `crates/template/templates/`，可作为自制模板的起点。时钟和置顶进度只在配置了自定义叠加层时每秒刷新一次，并且只有用到它们的节点会随之重绘。

包清单（`package.toml`）还支持声明 `capabilities = ["template"]` / `["template", "script"]`（附带 `templates/*.vue` 单文件组件模板包）以及 `[script]` 中的 `reads`、`memory_mb`，使第三方面板与自定义组件能与任意皮肤的设计系统无缝融合。

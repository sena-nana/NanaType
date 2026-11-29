# Strings only NanaType Editor shows (feature `editor`).

## 编辑器窗口
editor-app-title = NanaType 包编辑器
editor-app-subtitle = 新建、编辑、签名和调试 NanaType 包。导出的 .ntpkg 在 NanaType 中导入后才会生效。
editor-data-dir = 数据目录：{ $path }
editor-data-dir-open = 打开

# Package provenance and explicit script consent
pkgedit-title = 包编辑器
pkgedit-intro = 修改只保存在草稿里，导出 .ntpkg 并导入后才会生效。
pkgedit-kind-skin = 纯皮肤
pkgedit-kind-resources = 纯资源
pkgedit-kind-lua = 纯 Lua
pkgedit-kind-sounds = 纯音效包
pkgedit-kind-mixed = 混装
pkgedit-id-placeholder = 包 ID，例如 my.package
pkgedit-new = 新建
pkgedit-open-file = 打开 .ntpkg…
pkgedit-drafts = 草稿
pkgedit-drafts-none = 还没有保存的草稿。
pkgedit-open = 打开
pkgedit-discard = 丢弃草稿
pkgedit-discard-question = 永久删除这份草稿？已安装的包不受影响。
pkgedit-edit = 编辑
pkgedit-copy = 复制为新包
pkgedit-origin-new = 新建工程
pkgedit-origin-installed = 打开自已安装的包
pkgedit-origin-archive = 打开自文件
pkgedit-origin-copy = 衍生副本，来源
pkgedit-derived-from = 衍生自
pkgedit-derived-unsigned = 原签名已去除，此副本不代表原作者
pkgedit-unsaved = 有未保存的修改
pkgedit-saved-state = 草稿已保存
pkgedit-not-stored = 未修改
pkgedit-validating = 正在后台校验…
pkgedit-valid = 校验通过
pkgedit-errors = { $count } 个错误
pkgedit-save = 保存草稿
pkgedit-revert = 撤销到上次保存
pkgedit-export = 导出 .ntpkg…
pkgedit-close = 关闭
pkgedit-close-unsaved = 有未保存的修改。关闭前要保存为草稿吗？
pkgedit-close-save = 保存并关闭
pkgedit-close-discard = 不保存，关闭
pkgedit-tab-files = 文件
pkgedit-tab-package = 包信息
pkgedit-tab-signing = 发布
pkgedit-tab-preview = 预览
pkgedit-import = 导入素材…
pkgedit-remove = 移除文件
pkgedit-remove-question = 从草稿中移除这个文件？
pkgedit-read-only = 只读
pkgedit-format = 格式化
pkgedit-search = 在文件中搜索
pkgedit-search-next = 下一个
pkgedit-search-none = 无匹配
pkgedit-no-file = 选择左侧的文件。
pkgedit-binary = 文件信息
pkgedit-file-format = 格式
pkgedit-file-size = 大小
pkgedit-file-dependency = 来自依赖包（只读）
pkgedit-data-declared = 声明为数据
pkgedit-problems = 问题
pkgedit-no-problems = 没有发现问题。
pkgedit-manifest-invalid = package.toml 无法解析，请先在“文件”中修正。
pkgedit-manifest-protected = package.toml 受签名保护，只能查看。创建衍生副本后才能修改。
pkgedit-version = 版本
pkgedit-capabilities = 能力（启用皮肤或 Lua 时会补上起始文件）
pkgedit-dependencies-hint = 依赖按“包ID@精确版本”记录，添加后从已安装的包打包进草稿。
pkgedit-group-basic = 基本信息
pkgedit-group-listing = 兼容与展示
pkgedit-capabilities-title = 能力
pkgedit-dependencies-title = 依赖
pkgedit-dependency-add = 添加已安装的包
pkgedit-data = 声明的数据
pkgedit-data-none = 没有声明数据。
pkgedit-pipelines = 处理管线
pkgedit-pipelines-none = 没有声明处理管线。
pkgedit-data-missing = 文件不存在
pkgedit-data-add = 添加数据
pkgedit-data-id = 数据 ID
pkgedit-data-path = 文件路径
pkgedit-data-format = 格式
pkgedit-data-version = 格式版本
pkgedit-data-constraints = JSON 约束
pkgedit-data-constraints-hint = JSON 约束可选，只用于 JSON 数据，例如 {"{"}"type": "object", "required": ["items"]{"}"}。留空表示不限制。
pkgedit-entry-remove = 删除
pkgedit-entry-remove-question = 删除这条声明？
pkgedit-pipeline-add = 添加管线
pkgedit-pipeline-name = 管线名称
pkgedit-pipeline-processor = 处理器
pkgedit-pipeline-inputs = 输入：填写数据 ID（依赖包的数据写 pkg:包ID/数据ID），或写 管线名.输出 接入另一条管线。
pkgedit-pipeline-params = 参数，每行一个 名称 = 数值
pkgedit-pipeline-outputs = 输出
pkgedit-pipeline-unknown = 此处理器未注册，只能在源码中修改。
pkgedit-pipeline-broken = 这条声明无法解析，请在 skin.toml 中修改。
pkgedit-pipelines-no-skin = 处理管线写在 skin.toml 中，启用皮肤能力后才能声明。
pkgedit-skin-protected = skin.toml 受签名保护，只能查看。创建衍生副本后才能修改。
pkgedit-seal-note = 签名只说明受保护文件与签名时一致，不能证明作者身份；可编辑文件修改后签名仍然有效。
pkgedit-key-load = 使用本机签名密钥
pkgedit-key-none = 本机还没有签名密钥
pkgedit-key-create = 创建签名密钥
pkgedit-key-fingerprint = 本机签名密钥指纹
pkgedit-key-note = 私钥只保存在系统的受保护存储中（macOS 钥匙串、Windows DPAPI），不会写入包、日志、资源接口或插件进程。
pkgedit-protect = 选择要保护的文件。package.toml 总是受保护；签名后受保护文件只读，文件清单也会固定。
pkgedit-sign = 签发
pkgedit-signed-own = 此包由本机密钥签名。可以移除签名后修改，再重新签发。
pkgedit-signed-other = 此包由其他密钥签名，受保护文件只读。要修改它们，请创建去除原签名的衍生副本。
pkgedit-unseal = 移除签名以便修改
pkgedit-derive = 创建衍生副本
pkgedit-derive-hint = 衍生副本使用新的包 ID，记录来源并去除签名。
pkgedit-signing-title = 签名
pkgedit-key-title = 本机签名密钥
pkgedit-protect-title = 受保护的文件
pkgedit-derive-title = 复制为新包…
pkgedit-derive-id = 新包 ID
pkgedit-preview-none = 此工程没有皮肤，或皮肤还没通过校验。
pkgedit-debug-no-lua = 此工程没有声明 Lua 能力。
pkgedit-debug-risk = 调试会在独立的沙箱工作进程中运行当前草稿的脚本。它只能收到你发送的测试事件，结果只显示在这里；但脚本仍可能显示误导内容或占用资源。只运行你已经审查过的源码。修改任何文件都会停止脚本并需要重新确认。
pkgedit-debug-trust = 我已审查当前源码，信任它在调试进程中运行
pkgedit-debug-start = 启动
pkgedit-debug-stop = 停止
pkgedit-debug-clear = 清除结果
pkgedit-debug-events = 测试事件
pkgedit-debug-send = 发送
pkgedit-debug-invalid-json = 事件必须是带有字符串 type 字段的 JSON 对象。
pkgedit-debug-error = 脚本错误
pkgedit-debug-output = 返回的视图
pkgedit-debug-waiting = 等待脚本返回视图…
pkgedit-debug-idle = 脚本未运行。
pkgedit-debug-log = 记录
pkgedit-saved = 草稿已保存
pkgedit-open-failed = 无法打开工程
pkgedit-exported = 已导出
pkgedit-export-failed = 导出失败
pkgedit-debug-locate = 跳到出错位置

pkgedit-undo = 撤销

pkgedit-redo = 重做


pkgedit-recovery = 发现恢复快照

pkgedit-recover = 恢复

pkgedit-width = 宽度

pkgedit-height = 高度

pkgedit-simulate = 模拟 NanaType 个人配置

pkgedit-landscape = 横版

pkgedit-portrait = 竖版

pkgedit-narrow = 窄窗

pkgedit-default-size = 默认尺寸

pkgedit-static = 静态

pkgedit-play = 播放

pkgedit-reduced = 减少动态

pkgedit-effects-off = 关闭高级效果

pkgedit-replay = 重播

pkgedit-fit = 适应窗口

pkgedit-checker = 透明棋盘

pkgedit-white = 白色背景

pkgedit-dark = 深色背景

pkgedit-speaker = 示例说话人

pkgedit-preview-stale = 当前内容尚未通过校验，显示上一有效预览

pkgedit-preview-size-error = 请输入有效逻辑尺寸：宽 160–8192，高 96–8192


pkgedit-property-select = 请选择声明分组

pkgedit-up = 返回上一级

pkgedit-add-property-hint = 添加字段：名称与 TOML 值；分组可用内联表，列表使用数组

pkgedit-property-name = 字段名

pkgedit-add = 添加



pkgedit-inherit = 恢复继承

pkgedit-unbind = 明确解除参数绑定

pkgedit-bound-warning = 此值绑定了参数；替换前需要明确解除绑定

pkgedit-accept-disk = 接受磁盘版本

pkgedit-add-decor = 添加装饰

pkgedit-base = 基础皮肤



pkgedit-cover = 封面

pkgedit-description = 描述

pkgedit-disk-conflict = 磁盘冲突

pkgedit-duplicate = 复制元素

pkgedit-event-sequence = 事件序列（JSON 数组，最多 32 项）

pkgedit-file-target = 新建／移动到的包内路径

pkgedit-keep-local = 保留本地修改

pkgedit-layer-down = 下移一层

pkgedit-layer-up = 上移一层

pkgedit-layout-base = 基础布局

pkgedit-layout-rule = 断点规则

pkgedit-log-filter = 筛选日志

pkgedit-min-app = 最低应用版本

pkgedit-name = 名称

pkgedit-new-file = 新建文本文件

pkgedit-open-directory = 打开工程目录…

pkgedit-origin-directory = 目录工程

pkgedit-reference-auto = 清单引用，可自动修改

pkgedit-reference-manual = 程序引用，需要人工确认

pkgedit-rename = 重命名／移动


pkgedit-replace = 替换文件…

pkgedit-replace-all = 全部替换

pkgedit-replace-one = 替换当前匹配

pkgedit-replacement = 替换为

pkgedit-save-copy = 另存本地副本…

pkgedit-search-previous = 上一个

pkgedit-tags = 标签（逗号分隔）

pkgedit-unused-asset = 没有已识别的引用

pkgedit-tab-sounds = 音效

pkgedit-add-responsive = 创建横竖版布局

pkgedit-template = 填入模板

pkgedit-property-exists = 请输入一个尚未声明的字段名

pkgedit-reload-directory = 重新加载磁盘工程

pkgedit-source-too-large = 源码超过可编辑大小限制（1 MiB）。

pkgedit-layout-matched = 当前命中顺序，后层覆盖前层

pkgedit-bind = 绑定参数

pkgedit-pending-forms = 请先应用或放弃尚未提交的表单输入。

pkgedit-mode-design = 设计
pkgedit-mode-data = 数据与管线
pkgedit-mode-lua = Lua
pkgedit-project-menu = 工程菜单
pkgedit-toolbar = 编辑器工具栏
pkgedit-status = 工程状态
pkgedit-split-source = 画布旁显示源码
pkgedit-files-preview = 显示实时预览
pkgedit-drawer-close = 收起面板
pkgedit-custom-size = 自定义尺寸
pkgedit-stage-settings = 画布设置
pkgedit-stage-size = 预览逻辑尺寸（宽 × 高）
pkgedit-params-none = 这个皮肤没有声明参数。
pkgedit-preview-params = 预览参数
pkgedit-layers = 图层
pkgedit-canvas = 画布
pkgedit-inspector = 属性
pkgedit-add-field = 新增字段
pkgedit-section-reveal = 在源码中定位
pkgedit-files-none = 没有这类文件。
pkgedit-lua-sources = Lua 源码
pkgedit-sound-files = 音频文件
pkgedit-layer-dialogue = 对话框
pkgedit-layer-nameplate = 姓名牌
pkgedit-layer-portrait = 头像
pkgedit-layer-continue = 继续标识
pkgedit-layer-text = 正文
pkgedit-layer-decor = 装饰
pkgedit-layer-history = 历史
pkgedit-layer-chrome = 界面色
pkgedit-layer-effects = 效果
pkgedit-layer-fonts = 字体
pkgedit-layer-materials = 材质
pkgedit-layer-mention = 提及
pkgedit-layer-params = 参数
pkgedit-layer-param_groups = 参数分组
pkgedit-layer-presets = 预设
pkgedit-layer-shaders = 着色器
pkgedit-layer-sounds = 音效
pkgedit-layer-responsive = 响应式
pkgedit-layer-pipelines = 管线
pkgedit-layer-frame = 框体
pkgedit-cover-none = 无封面
pkgedit-data-select = 在左侧选择一项数据或管线，或用 + 添加。
pkgedit-debug-running = 脚本运行中
pkgedit-debug-stopped = 脚本未运行
pkgedit-debug-title = 调试
pkgedit-layout-target = 编辑层
pkgedit-pipeline-inputs-title = 输入
pkgedit-pipeline-params-title = 参数
pkgedit-problem-error = 错误
pkgedit-problem-warning = 警告
pkgedit-problems-more = 还有 { $count } 项未显示
pkgedit-protect-all = 全部保护
pkgedit-protect-none = 只保护 package.toml
pkgedit-publish-check = 校验
pkgedit-seal-status = 签名状态
pkgedit-side-toggle = 显示或隐藏侧栏
pkgedit-sound-add-variant = 添加变体
pkgedit-sound-advance = 继续
pkgedit-sound-audition = 试听
pkgedit-sound-effects = 命名音效
pkgedit-sound-effects-hint = 文本中的 [se=名称] 播放这里声明的音效。
pkgedit-sound-lines = 对话事件
pkgedit-sound-none = 无
pkgedit-sound-open = 对话开始
pkgedit-sound-se-add = 添加音效
pkgedit-sound-se-file = 选择音频即添加
pkgedit-sound-se-invalid = 音效名称只能使用字母、数字、_ 和 -，且不能与已有名称重复。
pkgedit-sound-se-name = 名称
pkgedit-sound-select = 在左侧选择一个音频文件来试听。
pkgedit-sound-typing = 打字音
pkgedit-sound-typing-hint = 每个字符从变体中取一个播放；下面的数值决定音量、音高浮动和播放间隔。
pkgedit-sound-typing-none = 还没有打字音变体。
pkgedit-sound-used = 被这些事件使用
pkgedit-stage-background = 背景
pkgedit-stage-sample = 示例说话人与文本
pkgedit-stop = 停止
pkgedit-tab-close = 关闭标签
pkgedit-volume = 试听音量
pkgedit-id = 包 ID
pkgedit-sound-volume = 音量
pkgedit-sound-pitch-jitter = 音高浮动
pkgedit-sound-every-n = 每几个字符播放
pkgedit-sound-min-interval = 最小间隔（毫秒）
pkgedit-sound-skip-punct = 跳过标点

## 创作模式、属性检查器、向导、素材库与发布流程
# 视图模式与通用按钮
pkgedit-mode-artist = 创作模式
pkgedit-mode-developer = 开发者模式
pkgedit-tab-assets = 素材库
pkgedit-inherited-parent = 继承自父皮肤
pkgedit-restore-default = 恢复继承值
pkgedit-raw-fields = 原始字段
pkgedit-unknown-fields = 其他字段
pkgedit-opt-enable = 启用
pkgedit-opt-remove = 移除
pkgedit-opt-edit = 编辑
pkgedit-keep-pos = 保持视觉位置
pkgedit-link-edges = 锁定四边
pkgedit-unit-px = px
pkgedit-unit-pct = %
pkgedit-add-item = 添加
pkgedit-remove-item = 删除
pkgedit-edit-nine-slice = 编辑九宫格
pkgedit-import-asset = 导入
pkgedit-create-param = 创建参数
pkgedit-create-param-id = 参数 ID
pkgedit-unbind-now = 解绑为字面值
pkgedit-param-bound-chip = 已绑定
pkgedit-builtin-fonts = 系统字体
pkgedit-package-assets = 包内资源

# 九宫格编辑器
pkgedit-9s-title = 九宫格编辑器
pkgedit-9s-auto20 = 自动 20%
pkgedit-9s-zoom-fit = 适应
pkgedit-9s-preview-wide = 宽幅预览 (320×90)
pkgedit-9s-preview-narrow = 窄幅预览 (140×120)
pkgedit-9s-no-image = 请先选择图片以编辑九宫格参考线
pkgedit-9s-close = 关闭

# 分组标题
pkgedit-grp-basic = 基础设置
pkgedit-grp-layout = 布局与间距
pkgedit-grp-surface = 外观与填充
pkgedit-grp-border = 边框
pkgedit-grp-typography = 字体与排版
pkgedit-grp-motion = 动效与显现
pkgedit-grp-effects = 特效与阴影
pkgedit-grp-advanced = 高级选项

# 方向与圆角
pkgedit-edge-top = 上
pkgedit-edge-right = 右
pkgedit-edge-bottom = 下
pkgedit-edge-left = 左
pkgedit-corner-tl = 左上
pkgedit-corner-tr = 右上
pkgedit-corner-br = 右下
pkgedit-corner-bl = 左下

# 颜色角色
pkgedit-role-box = 框体色
pkgedit-role-border = 边框色
pkgedit-role-accent = 强调色
pkgedit-role-text = 正文色
pkgedit-role-name = 名牌色
pkgedit-role-name-text = 名牌字色

# 区块与可选表
pkgedit-sec-box = 框体
pkgedit-sec-reveal = 显现节奏
pkgedit-sec-punct = 标点停顿
pkgedit-sec-entrance = 入场动画
pkgedit-sec-reply = 回复引用
pkgedit-sec-sweep = 表面扫光
pkgedit-sec-avatar = 头像
pkgedit-sec-chat = 实时聊天
pkgedit-opt-frame = 九宫格贴图框
pkgedit-opt-gradient = 渐变填充
pkgedit-opt-shadow = 盒阴影
pkgedit-opt-text-shadow = 文字阴影
pkgedit-opt-stroke = 文字描边
pkgedit-opt-tail = 气泡尾巴
pkgedit-opt-responsive = 响应式布局规则
pkgedit-opt-fonts-latin = 西文回退字体
pkgedit-opt-exit = 退场动画
pkgedit-opt-light = 字形光斑
pkgedit-opt-scramble = 乱码解密动效
pkgedit-opt-decor-motion = 待机漂浮动效
pkgedit-opt-typography = 逐字排版样式
pkgedit-opt-name-plate = 名牌胶囊
pkgedit-opt-panel = 历史面板
pkgedit-opt-title = 面板标题
pkgedit-opt-event = 事件卡片行
pkgedit-opt-badge = 金额徽章
pkgedit-opt-separator = 说话人分隔线
pkgedit-opt-recede = 旧消息渐隐

# 字段标签
pkgedit-field-appearance = 主题明暗
pkgedit-field-accent = 强调色
pkgedit-field-surface = 表面底色
pkgedit-field-text-color = 文字颜色
pkgedit-field-fill-color = 填充颜色
pkgedit-field-border-color = 边框颜色
pkgedit-field-inner-border-color = 内边框颜色
pkgedit-field-glow = 发光颜色
pkgedit-field-ring-color = 光环颜色
pkgedit-field-name-color = 名称颜色
pkgedit-field-time-color = 时间颜色
pkgedit-field-bubble-color = 气泡填充色
pkgedit-field-icon-color = 图标颜色
pkgedit-field-initial-color = 首字颜色
pkgedit-field-font-file = 字体文件
pkgedit-field-font-families = 字体族列表
pkgedit-field-font-family = 字体族
pkgedit-field-font-weight = 字重
pkgedit-field-font-size = 字号
pkgedit-field-font-role = 字体角色
pkgedit-field-region = 区域尺寸
pkgedit-field-overscan = 溢出留白
pkgedit-field-padding = 内边距
pkgedit-field-padding-xy = 内边距 (水平/垂直)
pkgedit-field-margin = 外边距
pkgedit-field-inset = 内缩距
pkgedit-field-overflow = 文本溢出处理
pkgedit-field-overflow-auto-ms = 自动翻页延迟
pkgedit-field-background = 背景色
pkgedit-field-width-fraction = 宽度占比
pkgedit-field-radius = 圆角半径
pkgedit-field-radii = 四角圆角
pkgedit-field-contour = 轮廓预设
pkgedit-field-border-width = 边框宽度
pkgedit-field-border-widths = 四边线宽
pkgedit-field-border-style = 边框线型
pkgedit-field-inner-border-width = 内边框宽度
pkgedit-field-ring-width = 光环宽度
pkgedit-field-glow-blur = 发光模糊
pkgedit-field-shadows = 阴影列表
pkgedit-field-material = 材质滤镜
pkgedit-field-border-material = 边框材质
pkgedit-field-shader = 着色器
pkgedit-field-side = 位置方向
pkgedit-field-tail-at = 水平位置
pkgedit-field-tail-length = 尾巴长度
pkgedit-field-tail-lean = 尖端偏移
pkgedit-field-tail-shadow = 同步投影
pkgedit-field-width = 宽度
pkgedit-field-height = 高度
pkgedit-field-line-height = 行高倍数
pkgedit-field-letter-spacing = 字间距
pkgedit-field-align = 对齐方式
pkgedit-field-visible = 显示
pkgedit-field-enabled = 启用
pkgedit-field-anchor = 锚点
pkgedit-field-offset = 偏移量
pkgedit-field-rotate = 旋转角度
pkgedit-field-opacity = 不透明度
pkgedit-field-size = 尺寸
pkgedit-field-image = 图片
pkgedit-field-image-size = 图片尺寸
pkgedit-field-variants = 表情差分映射
pkgedit-field-glyph = 符号字符
pkgedit-field-motion = 动效样式
pkgedit-field-bob-px = 浮动幅度
pkgedit-field-period-s = 周期时长
pkgedit-field-frames = 帧数
pkgedit-field-fps = 帧率
pkgedit-field-base-ms = 单字基准延迟
pkgedit-field-cjk-factor = 中日韩字符系数
pkgedit-field-space-ms = 空格延迟
pkgedit-field-comma-ms = 逗号停顿
pkgedit-field-stop-ms = 句号停顿
pkgedit-field-ellipsis-ms = 省略号停顿
pkgedit-field-entrance = 入场效果
pkgedit-field-scope = 作用范围
pkgedit-field-duration-ms = 持续时间
pkgedit-field-ease = 缓动曲线
pkgedit-field-intensity = 强度
pkgedit-field-alphabet = 替换字符集
pkgedit-field-interval-ms = 切换间隔
pkgedit-field-entrance-ms = 入场时长
pkgedit-field-exit-hold-ms = 退场停留
pkgedit-field-exit-ms = 退场时长
pkgedit-field-layer = 层级
pkgedit-field-when = 显示时机
pkgedit-field-motif = 纹样
pkgedit-field-amplitude = 振幅
pkgedit-field-phase = 相位
pkgedit-field-aspect-ratio = 宽高比
pkgedit-field-max-fraction = 最大占比
pkgedit-field-min-window = 最小窗口
pkgedit-field-polygon = 多边形顶点
pkgedit-field-responsive-rules = 断点规则
pkgedit-field-slice = 切片边距
pkgedit-field-scale = 缩放倍率
pkgedit-field-slice-fill = 填充中心
pkgedit-field-slice-repeat = 边缘平铺
pkgedit-field-layout-inset = 预留边距
pkgedit-field-gradient-kind = 渐变类型
pkgedit-field-angle = 角度
pkgedit-field-center = 中心点
pkgedit-field-circle = 正圆扩散
pkgedit-field-gradient-stops = 色标列表
pkgedit-field-dx = 水平偏移
pkgedit-field-dy = 垂直偏移
pkgedit-field-blur = 模糊半径
pkgedit-field-history-layout = 行布局
pkgedit-field-group-speakers = 合并同人连续消息
pkgedit-field-hide-latest = 隐藏当前正在说的一条
pkgedit-field-gap = 行间距
pkgedit-field-row-padding = 行内边距
pkgedit-field-column-inset = 列内缩
pkgedit-field-name-weight = 名称字重
pkgedit-field-name-width = 名称列宽
pkgedit-field-name-format = 名称格式
pkgedit-field-time-size = 时间字号
pkgedit-field-time-seconds = 显示秒数
pkgedit-field-avatar-shape = 头像形状
pkgedit-field-title-text = 标题文本
pkgedit-field-text-scale = 文字缩放
pkgedit-field-event-layout = 事件布局
pkgedit-field-price-color = 金额着色目标
pkgedit-field-fade = 边缘渐隐
pkgedit-field-recede-step = 逐条衰减步长
pkgedit-field-recede-floor = 最低不透明度
pkgedit-field-show-avatar = 显示头像
pkgedit-field-initial-scale = 首字缩放
pkgedit-field-speaker-initial = 仅首字着说话人色
pkgedit-field-glyph-scales = 逐字缩放列表
pkgedit-field-shake-px = 抖动幅度
pkgedit-field-shake-hz = 抖动频率
pkgedit-field-wave-px = 波浪幅度
pkgedit-field-wave-period = 波浪周期
pkgedit-field-jump-px = 跳跃高度
pkgedit-field-jump-period = 跳跃周期
pkgedit-field-pulse-amount = 脉冲幅度
pkgedit-field-pulse-period = 脉冲周期
pkgedit-field-flicker-amount = 闪烁幅度
pkgedit-field-flicker-hz = 闪烁频率
pkgedit-field-rainbow-period = 彩虹周期
pkgedit-field-screen-shake-px = 震屏幅度
pkgedit-field-contrast-guard = 对比度保护

# 枚举选项
pkgedit-enum-light = 浅色
pkgedit-enum-dark = 深色
pkgedit-enum-scroll = 滚动
pkgedit-enum-clip = 裁剪
pkgedit-enum-page = 分页
pkgedit-enum-ticker = 横幅滚动
pkgedit-enum-solid = 实线
pkgedit-enum-dashed = 虚线
pkgedit-enum-dotted = 点线
pkgedit-enum-start = 靠左
pkgedit-enum-center = 居中
pkgedit-enum-end = 靠右
pkgedit-enum-none = 无
pkgedit-enum-bob = 上下浮动
pkgedit-enum-blink = 闪烁
pkgedit-enum-pulse = 呼吸脉冲
pkgedit-enum-fade = 淡入
pkgedit-enum-pop = 弹跳放大
pkgedit-enum-slide-up = 上滑
pkgedit-enum-slide-left = 左滑
pkgedit-enum-slide-right = 右滑
pkgedit-enum-drop = 坠落
pkgedit-enum-stamp = 盖章
pkgedit-enum-unfold = 展开
pkgedit-enum-tilt = 倾斜
pkgedit-enum-glyph = 逐字
pkgedit-enum-text = 整行
pkgedit-enum-below = 框体下方
pkgedit-enum-above = 框体上方
pkgedit-enum-always = 始终显示
pkgedit-enum-speaker = 仅带说话人时
pkgedit-enum-display = 仅主显示框
pkgedit-enum-body = 正文
pkgedit-enum-name = 名称
pkgedit-enum-accent = 强调
pkgedit-enum-float = 漂浮
pkgedit-enum-breathe = 呼吸
pkgedit-enum-linear = 线性渐变
pkgedit-enum-radial = 径向渐变
pkgedit-enum-circle = 圆形
pkgedit-enum-square = 方形
pkgedit-enum-stack = 上下堆叠
pkgedit-enum-inline = 行内并排
pkgedit-enum-smooth = 平滑
pkgedit-enum-gentle = 柔和
pkgedit-enum-overshoot = 回弹
pkgedit-enum-bubble = 气泡样式
pkgedit-enum-card = 卡片样式
pkgedit-enum-notice = 通知样式
pkgedit-enum-fill = 填充
pkgedit-enum-border = 边框
pkgedit-enum-badge = 徽章

# 轮廓预设
pkgedit-contour-rounded = 圆角矩形
pkgedit-contour-orbit = 轨道胶囊
pkgedit-contour-hud = 机能 HUD
pkgedit-contour-parchment = 羊皮卷轴
pkgedit-contour-cinema = 电影宽幕
pkgedit-contour-rpg = 经典 RPG
pkgedit-contour-slant = 斜切动感
pkgedit-contour-cloud = 云朵气泡
pkgedit-contour-chat = 聊天窗
pkgedit-contour-comic = 漫画分格
pkgedit-contour-terminal = 终端机
pkgedit-contour-pixel = 像素风
pkgedit-contour-sakura = 樱花印记
pkgedit-contour-ink = 水墨边
pkgedit-contour-ribbon = 丝带徽标
pkgedit-contour-seal = 火漆印章

# 纹样预设
pkgedit-motif-rose = 玫瑰
pkgedit-motif-moon = 弦月
pkgedit-motif-leaf = 叶片
pkgedit-motif-jellyfish = 水母
pkgedit-motif-lantern = 灯笼
pkgedit-motif-citrus-slice = 柑橘片
pkgedit-motif-orbit = 星轨
pkgedit-motif-sparkle = 星芒
pkgedit-motif-blossom = 花簇
pkgedit-motif-petal = 花瓣
pkgedit-motif-flourish = 花饰线
pkgedit-motif-rays = 放射线
pkgedit-motif-halftone = 网点
pkgedit-motif-fold = 折角
pkgedit-motif-circuit = 电路
pkgedit-motif-paper = 纸签

# 创作模式友好诊断
pkgedit-diag-missing-asset = 引用的图片或字体文件缺失，请重新选择或导入
pkgedit-diag-invalid-color = 颜色格式无效，请使用取色器或 #RRGGBB 十六进制颜色
pkgedit-diag-font-error = 字体设置或字体文件无法加载，请选择有效字体
pkgedit-diag-nine-slice = 九宫格边距超出图片尺寸或无效，请在九宫格编辑器中调整
pkgedit-diag-shader = 着色器或材质预设存在错误，请检查目标或源码
pkgedit-diag-dependency = 基础皮肤或依赖版本无法解析，请在“包信息”中重新选择基础皮肤
pkgedit-diag-out-of-range = 数值超出允许范围，请调整至有效区间内
pkgedit-diag-syntax = 配置语法有误，请检查对应配置块

# 设计模式对象树、装饰预设、扩展动效与画布
pkgedit-tree-dialogue = 展示框
pkgedit-tree-history = 历史记录
pkgedit-tree-global = 全局视觉
pkgedit-tree-extended = 扩展配置
pkgedit-tree-modified = 本地已修改
pkgedit-layer-box = 框体与背景
pkgedit-layer-tail = 气泡尾巴
pkgedit-layer-reveal = 显现与动效
pkgedit-layer-reply = 回复引用
pkgedit-layer-sweep = 扫光
pkgedit-layer-param_checks = 对比度守卫
pkgedit-decor-add-image = 图片装饰
pkgedit-decor-add-motif = 内置纹样
pkgedit-decor-add-text = 文字 / 徽章
pkgedit-decor-add-shape = 几何图形
pkgedit-decor-layer-above = 置于框上
pkgedit-decor-layer-below = 置于框下
pkgedit-decor-toggle-layer = 切换框上/框下
pkgedit-decor-pick-image = 选择包内图片
pkgedit-decor-text-prompt = 符号或短标签（最多 8 字）
pkgedit-ext-shaders = 预设着色器特效
pkgedit-ext-materials = 预设材质滤镜
pkgedit-ext-params = 用户参数与预设方案
pkgedit-ext-apply = 应用
pkgedit-ext-shader-target = 作用目标
pkgedit-ext-material-target = 材质位置
pkgedit-ext-save-preset = 将当前预览参数存为预设
pkgedit-ext-preset-id = 预设 ID
pkgedit-ext-preset-name = 预设显示名称
pkgedit-ext-add-param = 新建参数
pkgedit-ext-param-id = 参数 ID
pkgedit-ext-param-type = 类型
pkgedit-ext-param-default = 默认值
pkgedit-ext-static-fallback = 静态回退
pkgedit-fx-sparkle-particles = 星尘微粒
pkgedit-fx-breathing-glow = 呼吸描边光
pkgedit-fx-scanline-crt = CRT 扫描线
pkgedit-fx-hologram-shimmer = 全息虹彩扫光
pkgedit-fx-sakura-drift = 樱瓣浮光
pkgedit-fx-soft-vignette = 柔光暗角
pkgedit-fx-neon-pulse = 霓虹流光边框
pkgedit-mat-paper-grain = 纸纹肌理
pkgedit-mat-frosted-grain = 磨砂微粒
pkgedit-mat-foil-sheen = 金属箔高光
pkgedit-mat-pencil-tooth = 彩铅笔触
pkgedit-mat-metallic-ink = 金属油墨
pkgedit-mat-ink-dissolve = 墨迹消融
pkgedit-mat-scan-reveal = 扫描显现
pkgedit-stage-scenario = 测试场景
pkgedit-scenario-standard = 标准台词
pkgedit-scenario-long = 超长昵称与多行压力测试
pkgedit-scenario-no-speaker = 无说话人
pkgedit-scenario-reply = 带回复引用与 @ 标签
pkgedit-scenario-portrait = 立绘表情差分
pkgedit-scenario-history = 历史事件全景
pkgedit-scenario-custom = 自定义文本
pkgedit-greenscreen = OBS 绿幕 (#00b140)
pkgedit-layout-auto = 自动匹配写入层
pkgedit-layout-overridden = 当前尺寸被 { $layer } 覆盖
pkgedit-layout-switch-to = 切换到 { $layer }

# 启动台与两步新建向导
pkgedit-launcher-new-btn = 新建包 / 皮肤…
pkgedit-launcher-my-packages = 我的包
pkgedit-launcher-builtin-skins = 内置皮肤
pkgedit-launcher-search = 搜索已安装的包…
pkgedit-launcher-filter-all = 全部
pkgedit-launcher-create-from = 基于此新建…
pkgedit-launcher-no-matches = 没有匹配筛选条件的已安装包。
pkgedit-wizard-title = 新建包向导
pkgedit-wizard-step1 = 第 1 步：选择创作目标
pkgedit-wizard-step2 = 第 2 步：选择模板与信息
pkgedit-wizard-goal-skin = 制作皮肤
pkgedit-wizard-goal-skin-desc = 外观框体、字体、立绘与动效（默认创作模式）
pkgedit-wizard-goal-sounds = 制作音效包
pkgedit-wizard-goal-sounds-desc = 打字音、对话切换音与命名音效
pkgedit-wizard-goal-resources = 制作素材 / 字体包
pkgedit-wizard-goal-resources-desc = 可供其他皮肤复用的字体、图片或结构化数据
pkgedit-wizard-goal-plugin = 开发者插件
pkgedit-wizard-goal-plugin-desc = 包含 Lua 脚本、自定义视图与数据管线（默认开发者模式）
pkgedit-wizard-dev-variant = 插件形态
pkgedit-wizard-next = 下一步
pkgedit-wizard-back = 上一步
pkgedit-wizard-create = 创建并开始
pkgedit-wizard-template = 起始模板
pkgedit-wizard-blank = 空白画布
pkgedit-wizard-blank-desc = 带清晰可见框体与文字的纯净起点
pkgedit-wizard-derive-mode = 创建方式
pkgedit-wizard-inherit = 继承基础皮肤（推荐）
pkgedit-wizard-inherit-desc = 自动关联 base 与依赖，仅保存你修改的属性
pkgedit-wizard-copy = 独立完整复制
pkgedit-wizard-copy-desc = 复制完整样式与素材，不依赖原皮肤
pkgedit-wizard-display-name = 展示名称
pkgedit-wizard-display-name-ph = 我的皮肤
pkgedit-wizard-author = 作者
pkgedit-wizard-author-ph = 你的名字
pkgedit-wizard-license = 许可证
pkgedit-wizard-license-custom = 自定义…
pkgedit-wizard-license-ph = 例如 CC-BY-4.0 或 All Rights Reserved
pkgedit-wizard-advanced-id = 高级：自定义包 ID
pkgedit-wizard-id-auto = 自动生成的 ID

# 素材库
pkgedit-assets-title = 素材库
pkgedit-files-view-assets = 素材库
pkgedit-files-view-code = 文件与源码
pkgedit-assets-filter-all = 全部
pkgedit-assets-filter-images = 图片
pkgedit-assets-filter-fonts = 字体
pkgedit-assets-filter-audio = 音频
pkgedit-assets-filter-other = 其他
pkgedit-assets-unused-only = 仅看未使用
pkgedit-assets-search = 搜索素材…
pkgedit-assets-none = 没有符合当前筛选条件的素材。
pkgedit-assets-refs-count = { $count } 处引用
pkgedit-assets-unused-badge = 未使用
pkgedit-assets-apply-9slice = 设为对话框九宫格框体
pkgedit-assets-apply-decor = 添加为装饰图层
pkgedit-assets-apply-portrait = 设为角色立绘
pkgedit-assets-apply-cover = 设为封面图
pkgedit-assets-apply-font-body = 设为正文字体
pkgedit-assets-apply-font-name = 设为名牌字体
pkgedit-assets-apply-font-accent = 设为强调字体
pkgedit-assets-font-specimen = Aa 永 123
pkgedit-assets-rename-label = 新路径
pkgedit-assets-select-hint = 选择一张素材卡片以查看详情与快捷操作。

# 包信息与三级发布流程
pkgedit-pkg-capture-cover = 截取当前画布作为封面
pkgedit-pkg-import-cover = 导入封面图片…
pkgedit-pkg-other-locales = 其他语言
pkgedit-pkg-base-none = 无（独立皮肤）
pkgedit-pkg-tags-official = 分类标签
pkgedit-pkg-tags-custom = 自定义标签（逗号分隔）
pkgedit-pkg-created-today = 今天
pkgedit-pkg-advanced-section = 高级：包能力与依赖
pkgedit-tag-classic = 经典
pkgedit-tag-streaming = 直播
pkgedit-tag-game = 游戏
pkgedit-tag-retro = 复古
pkgedit-tag-cute = 可爱
pkgedit-tag-elegant = 优雅
pkgedit-tag-minimal = 极简
pkgedit-publish-stage1 = 1. 发布前检查清单
pkgedit-publish-stage2 = 2. 分发与保护级别
pkgedit-publish-stage3 = 3. 导出安装包
pkgedit-publish-locate-fix = 定位并修复
pkgedit-publish-warn-cover = 尚未设置封面图
pkgedit-publish-warn-author = 尚未填写作者名
pkgedit-publish-warn-license = 尚未填写许可证
pkgedit-publish-warn-unused = 包内有 { $count } 个未引用的素材
pkgedit-publish-jump-assets = 前往素材库查看
pkgedit-publish-jump-package = 前往包信息填写
pkgedit-publish-summary = 检查通过 · { $files } 个文件 · { $size }
pkgedit-tier-open-title = 公开分享（不签名）
pkgedit-tier-open-desc = 不添加签名，所有人都可以自由打开与修改
pkgedit-tier-standard-title = 标准发布（推荐）
pkgedit-tier-standard-desc = 签名保护 package.toml，保留样式与素材可二创
pkgedit-tier-locked-title = 锁定发行（防篡改）
pkgedit-tier-locked-desc = 签名并锁定清单、样式与全部素材为只读
pkgedit-tier-apply-open = 设为公开分享
pkgedit-tier-apply-standard = 签名为标准发布
pkgedit-tier-apply-locked = 签名为锁定发行
pkgedit-tier-active = 当前状态
pkgedit-publish-advanced = 高级签名选项
pkgedit-dependencies-none = 暂未声明依赖。

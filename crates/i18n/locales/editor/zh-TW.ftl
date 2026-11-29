# Strings only NanaType Editor shows (feature `editor`).

## 編輯器視窗
editor-app-title = NanaType 包編輯器
editor-app-subtitle = 新增、編輯、簽名和除錯 NanaType 包。匯出的 .ntpkg 在 NanaType 中匯入後才會生效。
editor-data-dir = 資料目錄：{ $path }
editor-data-dir-open = 開啟

# Package provenance and explicit script consent
pkgedit-title = 包編輯器
pkgedit-intro = 修改只儲存在草稿裡，匯出 .ntpkg 並匯入後才會生效。
pkgedit-kind-skin = 純皮膚
pkgedit-kind-resources = 純資源
pkgedit-kind-lua = 純 Lua
pkgedit-kind-sounds = 純音效包
pkgedit-kind-mixed = 混裝
pkgedit-id-placeholder = 包 ID，例如 my.package
pkgedit-new = 新增
pkgedit-open-file = 開啟 .ntpkg…
pkgedit-drafts = 草稿
pkgedit-drafts-none = 還沒有儲存的草稿。
pkgedit-open = 開啟
pkgedit-discard = 丟棄草稿
pkgedit-discard-question = 永久刪除這份草稿？已安裝的包不受影響。
pkgedit-edit = 編輯
pkgedit-copy = 複製為新包
pkgedit-origin-new = 新增專案
pkgedit-origin-installed = 開啟自已安裝的包
pkgedit-origin-archive = 開啟自檔案
pkgedit-origin-copy = 衍生副本，來源
pkgedit-derived-from = 衍生自
pkgedit-derived-unsigned = 原簽名已去除，此副本不代表原作者
pkgedit-unsaved = 有未儲存的修改
pkgedit-saved-state = 草稿已儲存
pkgedit-not-stored = 未修改
pkgedit-validating = 正在後台校驗…
pkgedit-valid = 校驗通過
pkgedit-errors = { $count } 個錯誤
pkgedit-save = 儲存草稿
pkgedit-revert = 撤銷到上次儲存
pkgedit-export = 匯出 .ntpkg…
pkgedit-close = 關閉
pkgedit-close-unsaved = 有未儲存的修改。關閉前要儲存為草稿嗎？
pkgedit-close-save = 儲存並關閉
pkgedit-close-discard = 不儲存，關閉
pkgedit-tab-files = 檔案
pkgedit-tab-package = 包資訊
pkgedit-tab-signing = 釋出
pkgedit-tab-preview = 預覽
pkgedit-import = 匯入素材…
pkgedit-remove = 移除檔案
pkgedit-remove-question = 從草稿中移除這個檔案？
pkgedit-read-only = 只讀
pkgedit-format = 格式化
pkgedit-search = 在檔案中搜索
pkgedit-search-next = 下一個
pkgedit-search-none = 無匹配
pkgedit-no-file = 選擇左側的檔案。
pkgedit-binary = 檔案資訊
pkgedit-file-format = 格式
pkgedit-file-size = 大小
pkgedit-file-dependency = 來自依賴包（只讀）
pkgedit-data-declared = 宣告為資料
pkgedit-problems = 問題
pkgedit-no-problems = 沒有發現問題。
pkgedit-manifest-invalid = package.toml 無法解析，請先在“檔案”中修正。
pkgedit-manifest-protected = package.toml 受簽名保護，只能檢視。建立衍生副本後才能修改。
pkgedit-version = 版本
pkgedit-capabilities = 能力（啟用皮膚或 Lua 時會補上起始檔案）
pkgedit-dependencies-hint = 依賴按“包ID@精確版本”記錄，新增後從已安裝的包打包進草稿。
pkgedit-group-basic = 基本資訊
pkgedit-group-listing = 相容與展示
pkgedit-capabilities-title = 能力
pkgedit-dependencies-title = 依賴
pkgedit-dependency-add = 新增已安裝的包
pkgedit-data = 宣告的資料
pkgedit-data-none = 沒有宣告資料。
pkgedit-pipelines = 處理管線
pkgedit-pipelines-none = 沒有宣告處理管線。
pkgedit-data-missing = 檔案不存在
pkgedit-data-add = 新增資料
pkgedit-data-id = 資料 ID
pkgedit-data-path = 檔案路徑
pkgedit-data-format = 格式
pkgedit-data-version = 格式版本
pkgedit-data-constraints = JSON 約束
pkgedit-data-constraints-hint = JSON 約束可選，只用於 JSON 資料，例如 {"{"}"type": "object", "required": ["items"]{"}"}。留空表示不限制。
pkgedit-entry-remove = 刪除
pkgedit-entry-remove-question = 刪除這條宣告？
pkgedit-pipeline-add = 新增管線
pkgedit-pipeline-name = 管線名稱
pkgedit-pipeline-processor = 處理器
pkgedit-pipeline-inputs = 輸入：填寫資料 ID（依賴包的資料寫 pkg:包ID/資料ID），或寫 管線名.輸出 接入另一條管線。
pkgedit-pipeline-params = 參數，每行一個 名稱 = 數值
pkgedit-pipeline-outputs = 輸出
pkgedit-pipeline-unknown = 此處理器未註冊，只能在原始碼中修改。
pkgedit-pipeline-broken = 這條宣告無法解析，請在 skin.toml 中修改。
pkgedit-pipelines-no-skin = 處理管線寫在 skin.toml 中，啟用皮膚能力後才能宣告。
pkgedit-skin-protected = skin.toml 受簽名保護，只能檢視。建立衍生副本後才能修改。
pkgedit-seal-note = 簽名只說明受保護檔案與簽名時一致，不能證明作者身份；可編輯檔案修改後簽名仍然有效。
pkgedit-key-load = 使用本機簽名金鑰
pkgedit-key-none = 本機還沒有簽名金鑰
pkgedit-key-create = 建立簽名金鑰
pkgedit-key-fingerprint = 本機簽名金鑰指紋
pkgedit-key-note = 私鑰只儲存在系統的受保護儲存中（macOS 鑰匙串、Windows DPAPI），不會寫入包、日誌、資源介面或外掛程序。
pkgedit-protect = 選擇要保護的檔案。package.toml 總是受保護；簽名後受保護檔案只讀，檔案清單也會固定。
pkgedit-sign = 簽發
pkgedit-signed-own = 此包由本機金鑰簽名。可以移除簽名後修改，再重新簽發。
pkgedit-signed-other = 此包由其他金鑰簽名，受保護檔案只讀。要修改它們，請建立去除原簽名的衍生副本。
pkgedit-unseal = 移除簽名以便修改
pkgedit-derive = 建立衍生副本
pkgedit-derive-hint = 衍生副本使用新的包 ID，記錄來源並去除簽名。
pkgedit-signing-title = 簽名
pkgedit-key-title = 本機簽名金鑰
pkgedit-protect-title = 受保護的檔案
pkgedit-derive-title = 複製為新包…
pkgedit-derive-id = 新包 ID
pkgedit-preview-none = 此專案沒有皮膚，或皮膚還沒通過校驗。
pkgedit-debug-no-lua = 此專案沒有宣告 Lua 能力。
pkgedit-debug-risk = 除錯會在獨立的沙箱工作程序中執行目前草稿的腳本。它只能收到你傳送的測試事件，結果只顯示在這裡；但腳本仍可能顯示誤導內容或佔用資源。只執行你已經審查過的原始碼。修改任何檔案都會停止腳本並需要重新確認。
pkgedit-debug-trust = 我已審查目前原始碼，信任它在除錯程序中執行
pkgedit-debug-start = 啟動
pkgedit-debug-stop = 停止
pkgedit-debug-clear = 清除結果
pkgedit-debug-events = 測試事件
pkgedit-debug-send = 傳送
pkgedit-debug-invalid-json = 事件必須是帶有字串 type 欄位的 JSON 物件。
pkgedit-debug-error = 腳本錯誤
pkgedit-debug-output = 返回的檢視
pkgedit-debug-waiting = 等待腳本返回檢視…
pkgedit-debug-idle = 腳本未執行。
pkgedit-debug-log = 記錄
pkgedit-saved = 草稿已儲存
pkgedit-open-failed = 無法開啟專案
pkgedit-exported = 已匯出
pkgedit-export-failed = 匯出失敗
pkgedit-debug-locate = 跳到出錯位置

pkgedit-undo = 撤銷

pkgedit-redo = 重做


pkgedit-recovery = 發現恢復快照

pkgedit-recover = 恢復

pkgedit-width = 寬度

pkgedit-height = 高度

pkgedit-simulate = 模擬 NanaType 個人配置

pkgedit-landscape = 橫版

pkgedit-portrait = 豎版

pkgedit-narrow = 窄窗

pkgedit-default-size = 預設尺寸

pkgedit-static = 靜態

pkgedit-play = 播放

pkgedit-reduced = 減少動態

pkgedit-effects-off = 關閉高階效果

pkgedit-replay = 重播

pkgedit-fit = 適應視窗

pkgedit-checker = 透明棋盤

pkgedit-white = 白色背景

pkgedit-dark = 深色背景

pkgedit-speaker = 範例說話人

pkgedit-preview-stale = 目前內容尚未通過校驗，顯示上一有效預覽

pkgedit-preview-size-error = 請輸入有效邏輯尺寸：寬 160–8192，高 96–8192


pkgedit-property-select = 請選擇宣告分組

pkgedit-up = 返回上一級

pkgedit-add-property-hint = 新增欄位：名稱與 TOML 值；分組可用內聯表，列表使用陣列

pkgedit-property-name = 欄位名

pkgedit-add = 新增



pkgedit-inherit = 恢復繼承

pkgedit-unbind = 明確解除參數繫結

pkgedit-bound-warning = 此值綁定了參數；替換前需要明確解除繫結

pkgedit-accept-disk = 接受磁碟版本

pkgedit-add-decor = 新增裝飾

pkgedit-base = 基礎皮膚



pkgedit-cover = 封面

pkgedit-description = 描述

pkgedit-disk-conflict = 磁碟衝突

pkgedit-duplicate = 複製元素

pkgedit-event-sequence = 事件序列（JSON 陣列，最多 32 項）

pkgedit-file-target = 新增／移動到的包內路徑

pkgedit-keep-local = 保留本機修改

pkgedit-layer-down = 下移一層

pkgedit-layer-up = 上移一層

pkgedit-layout-base = 基礎佈局

pkgedit-layout-rule = 斷點規則

pkgedit-log-filter = 篩選日誌

pkgedit-min-app = 最低應用版本

pkgedit-name = 名稱

pkgedit-new-file = 新增文字檔案

pkgedit-open-directory = 開啟專案目錄…

pkgedit-origin-directory = 目錄專案

pkgedit-reference-auto = 清單引用，可自動修改

pkgedit-reference-manual = 程式引用，需要人工確認

pkgedit-rename = 重新命名／移動


pkgedit-replace = 替換檔案…

pkgedit-replace-all = 全部替換

pkgedit-replace-one = 替換目前匹配

pkgedit-replacement = 替換為

pkgedit-save-copy = 另存本機副本…

pkgedit-search-previous = 上一個

pkgedit-tags = 標籤（逗號分隔）

pkgedit-unused-asset = 沒有已辨識的引用

pkgedit-tab-sounds = 音效

pkgedit-add-responsive = 建立橫豎版佈局

pkgedit-template = 填入範本

pkgedit-property-exists = 請輸入一個尚未宣告的欄位名

pkgedit-reload-directory = 重新載入磁碟專案

pkgedit-source-too-large = 原始碼超過可編輯大小限制（1 MiB）。

pkgedit-layout-matched = 目前命中順序，後層覆蓋前層

pkgedit-bind = 繫結參數

pkgedit-pending-forms = 請先應用或放棄尚未提交的表單輸入。

pkgedit-mode-design = 設計
pkgedit-mode-data = 資料與管線
pkgedit-mode-lua = Lua
pkgedit-project-menu = 專案選單
pkgedit-toolbar = 編輯器工具欄
pkgedit-status = 專案狀態
pkgedit-split-source = 畫布旁顯示原始碼
pkgedit-files-preview = 顯示即時預覽
pkgedit-drawer-close = 收起面板
pkgedit-custom-size = 自訂尺寸
pkgedit-stage-settings = 畫布設定
pkgedit-stage-size = 預覽邏輯尺寸（寬 × 高）
pkgedit-params-none = 這個皮膚沒有宣告參數。
pkgedit-preview-params = 預覽參數
pkgedit-layers = 圖層
pkgedit-canvas = 畫布
pkgedit-inspector = 屬性
pkgedit-add-field = 新增欄位
pkgedit-section-reveal = 在原始碼中定位
pkgedit-files-none = 沒有這類檔案。
pkgedit-lua-sources = Lua 原始碼
pkgedit-sound-files = 音訊檔案
pkgedit-layer-dialogue = 對話方塊
pkgedit-layer-nameplate = 姓名牌
pkgedit-layer-portrait = 頭像
pkgedit-layer-continue = 繼續標識
pkgedit-layer-text = 正文
pkgedit-layer-decor = 裝飾
pkgedit-layer-history = 歷史
pkgedit-layer-chrome = 介面色
pkgedit-layer-effects = 效果
pkgedit-layer-fonts = 字型
pkgedit-layer-materials = 材質
pkgedit-layer-mention = 提及
pkgedit-layer-params = 參數
pkgedit-layer-param_groups = 參數分組
pkgedit-layer-presets = 預設
pkgedit-layer-shaders = 著色器
pkgedit-layer-sounds = 音效
pkgedit-layer-responsive = 響應式
pkgedit-layer-pipelines = 管線
pkgedit-layer-frame = 框體
pkgedit-cover-none = 無封面
pkgedit-data-select = 在左側選擇一項資料或管線，或用 + 新增。
pkgedit-debug-running = 腳本執行中
pkgedit-debug-stopped = 腳本未執行
pkgedit-debug-title = 除錯
pkgedit-layout-target = 編輯層
pkgedit-pipeline-inputs-title = 輸入
pkgedit-pipeline-params-title = 參數
pkgedit-problem-error = 錯誤
pkgedit-problem-warning = 警告
pkgedit-problems-more = 還有 { $count } 項未顯示
pkgedit-protect-all = 全部保護
pkgedit-protect-none = 只保護 package.toml
pkgedit-publish-check = 校驗
pkgedit-seal-status = 簽名狀態
pkgedit-side-toggle = 顯示或隱藏側欄
pkgedit-sound-add-variant = 新增變體
pkgedit-sound-advance = 繼續
pkgedit-sound-audition = 試聽
pkgedit-sound-effects = 命名音效
pkgedit-sound-effects-hint = 文字中的 [se=名稱] 播放這裡宣告的音效。
pkgedit-sound-lines = 對話事件
pkgedit-sound-none = 無
pkgedit-sound-open = 對話開始
pkgedit-sound-se-add = 新增音效
pkgedit-sound-se-file = 選擇音訊即新增
pkgedit-sound-se-invalid = 音效名稱只能使用字母、數字、_ 和 -，且不能與已有名稱重複。
pkgedit-sound-se-name = 名稱
pkgedit-sound-select = 在左側選擇一個音訊檔案來試聽。
pkgedit-sound-typing = 打字音
pkgedit-sound-typing-hint = 每個字元從變體中取一個播放；下面的數值決定音量、音高浮動和播放間隔。
pkgedit-sound-typing-none = 還沒有打字音變體。
pkgedit-sound-used = 被這些事件使用
pkgedit-stage-background = 背景
pkgedit-stage-sample = 範例說話人與文字
pkgedit-stop = 停止
pkgedit-tab-close = 關閉標籤
pkgedit-volume = 試聽音量
pkgedit-id = 包 ID
pkgedit-sound-volume = 音量
pkgedit-sound-pitch-jitter = 音高浮動
pkgedit-sound-every-n = 每幾個字元播放
pkgedit-sound-min-interval = 最小間隔（毫秒）
pkgedit-sound-skip-punct = 跳過標點

## 創作模式、屬性檢查器、精靈、素材庫與發布流程
# 檢視模式與通用按鈕
pkgedit-mode-artist = 創作模式
pkgedit-mode-developer = 開發者模式
pkgedit-tab-assets = 素材庫
pkgedit-inherited-parent = 繼承自父皮膚
pkgedit-restore-default = 恢復繼承值
pkgedit-raw-fields = 原始欄位
pkgedit-unknown-fields = 其他欄位
pkgedit-opt-enable = 啟用
pkgedit-opt-remove = 移除
pkgedit-opt-edit = 編輯
pkgedit-keep-pos = 保持視覺位置
pkgedit-link-edges = 鎖定四邊
pkgedit-unit-px = px
pkgedit-unit-pct = %
pkgedit-add-item = 新增
pkgedit-remove-item = 刪除
pkgedit-edit-nine-slice = 編輯九宮格
pkgedit-import-asset = 匯入
pkgedit-create-param = 建立參數
pkgedit-create-param-id = 參數 ID
pkgedit-unbind-now = 解綁為字面值
pkgedit-param-bound-chip = 已綁定
pkgedit-builtin-fonts = 系統字型
pkgedit-package-assets = 套件內資源

# 九宮格編輯器
pkgedit-9s-title = 九宮格編輯器
pkgedit-9s-auto20 = 自動 20%
pkgedit-9s-zoom-fit = 適應
pkgedit-9s-preview-wide = 寬幅預覽 (320×90)
pkgedit-9s-preview-narrow = 窄幅預覽 (140×120)
pkgedit-9s-no-image = 請先選擇圖片以編輯九宮格參考線
pkgedit-9s-close = 關閉

# 分組標題
pkgedit-grp-basic = 基礎設定
pkgedit-grp-layout = 版面與間距
pkgedit-grp-surface = 外觀與填充
pkgedit-grp-border = 邊框
pkgedit-grp-typography = 字型與排版
pkgedit-grp-motion = 動效與顯現
pkgedit-grp-effects = 特效與陰影
pkgedit-grp-advanced = 進階選項

# 方向與圓角
pkgedit-edge-top = 上
pkgedit-edge-right = 右
pkgedit-edge-bottom = 下
pkgedit-edge-left = 左
pkgedit-corner-tl = 左上
pkgedit-corner-tr = 右上
pkgedit-corner-br = 右下
pkgedit-corner-bl = 左下

# 顏色角色
pkgedit-role-box = 框體色
pkgedit-role-border = 邊框色
pkgedit-role-accent = 強調色
pkgedit-role-text = 正文色
pkgedit-role-name = 名牌色
pkgedit-role-name-text = 名牌字色

# 區塊與可選表
pkgedit-sec-box = 框體
pkgedit-sec-reveal = 顯現節奏
pkgedit-sec-punct = 標點停頓
pkgedit-sec-entrance = 入場動畫
pkgedit-sec-reply = 回覆引用
pkgedit-sec-sweep = 表面掃光
pkgedit-sec-avatar = 頭像
pkgedit-sec-chat = 即時聊天
pkgedit-opt-frame = 九宮格貼圖框
pkgedit-opt-gradient = 漸層填充
pkgedit-opt-shadow = 盒陰影
pkgedit-opt-text-shadow = 文字陰影
pkgedit-opt-stroke = 文字描邊
pkgedit-opt-tail = 氣泡尾巴
pkgedit-opt-responsive = 響應式版面規則
pkgedit-opt-fonts-latin = 西文回退字型
pkgedit-opt-exit = 退場動畫
pkgedit-opt-light = 字形光斑
pkgedit-opt-scramble = 亂碼解密動效
pkgedit-opt-decor-motion = 待機漂浮動效
pkgedit-opt-typography = 逐字排版樣式
pkgedit-opt-name-plate = 名牌膠囊
pkgedit-opt-panel = 歷史面板
pkgedit-opt-title = 面板標題
pkgedit-opt-event = 事件卡片列
pkgedit-opt-badge = 金額徽章
pkgedit-opt-separator = 說話人分隔線
pkgedit-opt-recede = 舊訊息漸隱

# 欄位標籤
pkgedit-field-appearance = 主題明暗
pkgedit-field-accent = 強調色
pkgedit-field-surface = 表面底色
pkgedit-field-text-color = 文字顏色
pkgedit-field-fill-color = 填充顏色
pkgedit-field-border-color = 邊框顏色
pkgedit-field-inner-border-color = 內邊框顏色
pkgedit-field-glow = 發光顏色
pkgedit-field-ring-color = 光環顏色
pkgedit-field-name-color = 名稱顏色
pkgedit-field-time-color = 時間顏色
pkgedit-field-bubble-color = 氣泡填充色
pkgedit-field-icon-color = 圖示顏色
pkgedit-field-initial-color = 首字顏色
pkgedit-field-font-file = 字型檔案
pkgedit-field-font-families = 字型家族列表
pkgedit-field-font-family = 字型家族
pkgedit-field-font-weight = 字重
pkgedit-field-font-size = 字號
pkgedit-field-font-role = 字型角色
pkgedit-field-region = 區域尺寸
pkgedit-field-overscan = 溢出留白
pkgedit-field-padding = 內邊距
pkgedit-field-padding-xy = 內邊距 (水平/垂直)
pkgedit-field-margin = 外邊距
pkgedit-field-inset = 內縮距
pkgedit-field-overflow = 文字溢出處理
pkgedit-field-overflow-auto-ms = 自動翻頁延遲
pkgedit-field-background = 背景色
pkgedit-field-width-fraction = 寬度佔比
pkgedit-field-radius = 圓角半徑
pkgedit-field-radii = 四角圓角
pkgedit-field-contour = 輪廓預設
pkgedit-field-border-width = 邊框寬度
pkgedit-field-border-widths = 四邊線寬
pkgedit-field-border-style = 邊框線型
pkgedit-field-inner-border-width = 內邊框寬度
pkgedit-field-ring-width = 光環寬度
pkgedit-field-glow-blur = 發光模糊
pkgedit-field-shadows = 陰影列表
pkgedit-field-material = 材質濾鏡
pkgedit-field-border-material = 邊框材質
pkgedit-field-shader = 著色器
pkgedit-field-side = 位置方向
pkgedit-field-tail-at = 水平位置
pkgedit-field-tail-length = 尾巴長度
pkgedit-field-tail-lean = 尖端偏移
pkgedit-field-tail-shadow = 同步投影
pkgedit-field-width = 寬度
pkgedit-field-height = 高度
pkgedit-field-line-height = 行高倍數
pkgedit-field-letter-spacing = 字間距
pkgedit-field-align = 對齊方式
pkgedit-field-visible = 顯示
pkgedit-field-enabled = 啟用
pkgedit-field-anchor = 錨點
pkgedit-field-offset = 偏移量
pkgedit-field-rotate = 旋轉角度
pkgedit-field-opacity = 不透明度
pkgedit-field-size = 尺寸
pkgedit-field-image = 圖片
pkgedit-field-image-size = 圖片尺寸
pkgedit-field-variants = 表情差分映射
pkgedit-field-glyph = 符號字元
pkgedit-field-motion = 動效樣式
pkgedit-field-bob-px = 浮動幅度
pkgedit-field-period-s = 週期時長
pkgedit-field-frames = 影格數
pkgedit-field-fps = 影格率
pkgedit-field-base-ms = 單字基準延遲
pkgedit-field-cjk-factor = 中日韓字元係數
pkgedit-field-space-ms = 空格延遲
pkgedit-field-comma-ms = 逗號停頓
pkgedit-field-stop-ms = 句號停頓
pkgedit-field-ellipsis-ms = 省略號停頓
pkgedit-field-entrance = 入場效果
pkgedit-field-scope = 作用範圍
pkgedit-field-duration-ms = 持續時間
pkgedit-field-ease = 緩動曲線
pkgedit-field-intensity = 強度
pkgedit-field-alphabet = 替換字元集
pkgedit-field-interval-ms = 切換間隔
pkgedit-field-entrance-ms = 入場時長
pkgedit-field-exit-hold-ms = 退場停留
pkgedit-field-exit-ms = 退場時長
pkgedit-field-layer = 層級
pkgedit-field-when = 顯示時機
pkgedit-field-motif = 紋樣
pkgedit-field-amplitude = 振幅
pkgedit-field-phase = 相位
pkgedit-field-aspect-ratio = 寬高比
pkgedit-field-max-fraction = 最大佔比
pkgedit-field-min-window = 最小視窗
pkgedit-field-polygon = 多邊形頂點
pkgedit-field-responsive-rules = 斷點規則
pkgedit-field-slice = 切片邊距
pkgedit-field-scale = 縮放倍率
pkgedit-field-slice-fill = 填充中心
pkgedit-field-slice-repeat = 邊緣平鋪
pkgedit-field-layout-inset = 預留邊距
pkgedit-field-gradient-kind = 漸層類型
pkgedit-field-angle = 角度
pkgedit-field-center = 中心點
pkgedit-field-circle = 正圓擴散
pkgedit-field-gradient-stops = 色標列表
pkgedit-field-dx = 水平偏移
pkgedit-field-dy = 垂直偏移
pkgedit-field-blur = 模糊半徑
pkgedit-field-history-layout = 列版面
pkgedit-field-group-speakers = 合併同人連續訊息
pkgedit-field-hide-latest = 隱藏目前正在說的一條
pkgedit-field-gap = 列間距
pkgedit-field-row-padding = 列內邊距
pkgedit-field-column-inset = 欄內縮
pkgedit-field-name-weight = 名稱字重
pkgedit-field-name-width = 名稱欄寬
pkgedit-field-name-format = 名稱格式
pkgedit-field-time-size = 時間字號
pkgedit-field-time-seconds = 顯示秒數
pkgedit-field-avatar-shape = 頭像形狀
pkgedit-field-title-text = 標題文字
pkgedit-field-text-scale = 文字縮放
pkgedit-field-event-layout = 事件版面
pkgedit-field-price-color = 金額著色目標
pkgedit-field-fade = 邊緣漸隱
pkgedit-field-recede-step = 逐條衰減步長
pkgedit-field-recede-floor = 最低不透明度
pkgedit-field-show-avatar = 顯示頭像
pkgedit-field-initial-scale = 首字縮放
pkgedit-field-speaker-initial = 僅首字著說話人色
pkgedit-field-glyph-scales = 逐字縮放列表
pkgedit-field-shake-px = 抖動幅度
pkgedit-field-shake-hz = 抖動頻率
pkgedit-field-wave-px = 波浪幅度
pkgedit-field-wave-period = 波浪週期
pkgedit-field-jump-px = 跳躍高度
pkgedit-field-jump-period = 跳躍週期
pkgedit-field-pulse-amount = 脈衝幅度
pkgedit-field-pulse-period = 脈衝週期
pkgedit-field-flicker-amount = 閃爍幅度
pkgedit-field-flicker-hz = 閃爍頻率
pkgedit-field-rainbow-period = 彩虹週期
pkgedit-field-screen-shake-px = 震屏幅度
pkgedit-field-contrast-guard = 對比度保護

# 枚舉選項
pkgedit-enum-light = 淺色
pkgedit-enum-dark = 深色
pkgedit-enum-scroll = 捲動
pkgedit-enum-clip = 裁切
pkgedit-enum-page = 分頁
pkgedit-enum-ticker = 橫幅捲動
pkgedit-enum-solid = 實線
pkgedit-enum-dashed = 虛線
pkgedit-enum-dotted = 點線
pkgedit-enum-start = 靠左
pkgedit-enum-center = 置中
pkgedit-enum-end = 靠右
pkgedit-enum-none = 無
pkgedit-enum-bob = 上下浮動
pkgedit-enum-blink = 閃爍
pkgedit-enum-pulse = 呼吸脈衝
pkgedit-enum-fade = 淡入
pkgedit-enum-pop = 彈跳放大
pkgedit-enum-slide-up = 上滑
pkgedit-enum-slide-left = 左滑
pkgedit-enum-slide-right = 右滑
pkgedit-enum-drop = 墜落
pkgedit-enum-stamp = 蓋章
pkgedit-enum-unfold = 展開
pkgedit-enum-tilt = 傾斜
pkgedit-enum-glyph = 逐字
pkgedit-enum-text = 整行
pkgedit-enum-below = 框體下方
pkgedit-enum-above = 框體上方
pkgedit-enum-always = 始終顯示
pkgedit-enum-speaker = 僅帶說話人時
pkgedit-enum-display = 僅主顯示框
pkgedit-enum-body = 正文
pkgedit-enum-name = 名稱
pkgedit-enum-accent = 強調
pkgedit-enum-float = 漂浮
pkgedit-enum-breathe = 呼吸
pkgedit-enum-linear = 線性漸層
pkgedit-enum-radial = 徑向漸層
pkgedit-enum-circle = 圓形
pkgedit-enum-square = 方形
pkgedit-enum-stack = 上下堆疊
pkgedit-enum-inline = 行內並排
pkgedit-enum-smooth = 平滑
pkgedit-enum-gentle = 柔和
pkgedit-enum-overshoot = 回彈
pkgedit-enum-bubble = 氣泡樣式
pkgedit-enum-card = 卡片樣式
pkgedit-enum-notice = 通知樣式
pkgedit-enum-fill = 填充
pkgedit-enum-border = 邊框
pkgedit-enum-badge = 徽章

# 輪廓預設
pkgedit-contour-rounded = 圓角矩形
pkgedit-contour-orbit = 軌道膠囊
pkgedit-contour-hud = 機能 HUD
pkgedit-contour-parchment = 羊皮卷軸
pkgedit-contour-cinema = 電影寬幕
pkgedit-contour-rpg = 經典 RPG
pkgedit-contour-slant = 斜切動感
pkgedit-contour-cloud = 雲朵氣泡
pkgedit-contour-chat = 聊天窗
pkgedit-contour-comic = 漫畫分格
pkgedit-contour-terminal = 終端機
pkgedit-contour-pixel = 像素風
pkgedit-contour-sakura = 櫻花印記
pkgedit-contour-ink = 水墨邊
pkgedit-contour-ribbon = 絲帶徽標
pkgedit-contour-seal = 火漆印章

# 紋樣預設
pkgedit-motif-rose = 玫瑰
pkgedit-motif-moon = 弦月
pkgedit-motif-leaf = 葉片
pkgedit-motif-jellyfish = 水母
pkgedit-motif-lantern = 燈籠
pkgedit-motif-citrus-slice = 柑橘片
pkgedit-motif-orbit = 星軌
pkgedit-motif-sparkle = 星芒
pkgedit-motif-blossom = 花簇
pkgedit-motif-petal = 花瓣
pkgedit-motif-flourish = 花飾線
pkgedit-motif-rays = 放射線
pkgedit-motif-halftone = 網點
pkgedit-motif-fold = 折角
pkgedit-motif-circuit = 電路
pkgedit-motif-paper = 紙籤

# 創作模式友好診斷
pkgedit-diag-missing-asset = 引用的圖片或字型檔案缺失，請重新選擇或匯入
pkgedit-diag-invalid-color = 顏色格式無效，請使用取色器或 #RRGGBB 十六進位顏色
pkgedit-diag-font-error = 字型設定或字型檔案無法載入，請選擇有效字型
pkgedit-diag-nine-slice = 九宮格邊距超出圖片尺寸或無效，請在九宮格編輯器中調整
pkgedit-diag-shader = 著色器或材質預設存在錯誤，請檢查目標或原始碼
pkgedit-diag-dependency = 基礎皮膚或依賴版本無法解析，請在「套件資訊」中重新選擇基礎皮膚
pkgedit-diag-out-of-range = 數值超出允許範圍，請調整至有效區間內
pkgedit-diag-syntax = 設定語法有誤，請檢查對應設定區塊

# 設計模式物件樹、裝飾預設、擴充動效與畫布
pkgedit-tree-dialogue = 展示框
pkgedit-tree-history = 歷史記錄
pkgedit-tree-global = 全域視覺
pkgedit-tree-extended = 擴充設定
pkgedit-tree-modified = 本機已修改
pkgedit-layer-box = 框體與背景
pkgedit-layer-tail = 氣泡尾巴
pkgedit-layer-reveal = 顯現與動效
pkgedit-layer-reply = 回覆引用
pkgedit-layer-sweep = 掃光
pkgedit-layer-param_checks = 對比度守衛
pkgedit-decor-add-image = 圖片裝飾
pkgedit-decor-add-motif = 內建紋樣
pkgedit-decor-add-text = 文字 / 徽章
pkgedit-decor-add-shape = 幾何圖形
pkgedit-decor-layer-above = 置於框上
pkgedit-decor-layer-below = 置於框下
pkgedit-decor-toggle-layer = 切換框上/框下
pkgedit-decor-pick-image = 選擇套件內圖片
pkgedit-decor-text-prompt = 符號或短標籤（最多 8 字）
pkgedit-ext-shaders = 預設著色器特效
pkgedit-ext-materials = 預設材質濾鏡
pkgedit-ext-params = 使用者參數與預設方案
pkgedit-ext-apply = 套用
pkgedit-ext-shader-target = 作用目標
pkgedit-ext-material-target = 材質位置
pkgedit-ext-save-preset = 將目前預覽參數存為預設
pkgedit-ext-preset-id = 預設 ID
pkgedit-ext-preset-name = 預設顯示名稱
pkgedit-ext-add-param = 新建參數
pkgedit-ext-param-id = 參數 ID
pkgedit-ext-param-type = 類型
pkgedit-ext-param-default = 預設值
pkgedit-ext-static-fallback = 靜態回退
pkgedit-fx-sparkle-particles = 星塵微粒
pkgedit-fx-breathing-glow = 呼吸描邊光
pkgedit-fx-scanline-crt = CRT 掃描線
pkgedit-fx-hologram-shimmer = 全息虹彩掃光
pkgedit-fx-sakura-drift = 櫻瓣浮光
pkgedit-fx-soft-vignette = 柔光暗角
pkgedit-fx-neon-pulse = 霓虹流光邊框
pkgedit-mat-paper-grain = 紙紋肌理
pkgedit-mat-frosted-grain = 磨砂微粒
pkgedit-mat-foil-sheen = 金屬箔高光
pkgedit-mat-pencil-tooth = 彩鉛筆觸
pkgedit-mat-metallic-ink = 金屬油墨
pkgedit-mat-ink-dissolve = 墨跡消融
pkgedit-mat-scan-reveal = 掃描顯現
pkgedit-stage-scenario = 測試場景
pkgedit-scenario-standard = 標準台詞
pkgedit-scenario-long = 超長暱稱與多行壓力測試
pkgedit-scenario-no-speaker = 無說話人
pkgedit-scenario-reply = 帶回覆引用與 @ 標籤
pkgedit-scenario-portrait = 立繪表情差分
pkgedit-scenario-history = 歷史事件全景
pkgedit-scenario-custom = 自訂文字
pkgedit-greenscreen = OBS 綠幕 (#00b140)
pkgedit-layout-auto = 自動匹配寫入層
pkgedit-layout-overridden = 目前尺寸被 { $layer } 覆蓋
pkgedit-layout-switch-to = 切換到 { $layer }

# 啟動台與兩步新建精靈
pkgedit-launcher-new-btn = 新建套件 / 皮膚…
pkgedit-launcher-my-packages = 我的套件
pkgedit-launcher-builtin-skins = 內建皮膚
pkgedit-launcher-search = 搜尋已安裝套件…
pkgedit-launcher-filter-all = 全部
pkgedit-launcher-create-from = 以此為基礎新建…
pkgedit-launcher-no-matches = 沒有符合篩選條件的已安裝套件。
pkgedit-wizard-title = 新建套件精靈
pkgedit-wizard-step1 = 第 1 步：選擇創作目標
pkgedit-wizard-step2 = 第 2 步：選擇範本與資訊
pkgedit-wizard-goal-skin = 製作皮膚
pkgedit-wizard-goal-skin-desc = 外觀框體、字型、立繪與動效（預設創作模式）
pkgedit-wizard-goal-sounds = 製作音效包
pkgedit-wizard-goal-sounds-desc = 打字音、對話切換音與命名音效
pkgedit-wizard-goal-resources = 製作素材 / 字型包
pkgedit-wizard-goal-resources-desc = 可供其他皮膚複用的字型、圖片或結構化資料
pkgedit-wizard-goal-plugin = 開發者外掛
pkgedit-wizard-goal-plugin-desc = 包含 Lua 腳本、自訂檢視與資料管線（預設開發者模式）
pkgedit-wizard-dev-variant = 外掛結構
pkgedit-wizard-next = 下一步
pkgedit-wizard-back = 上一步
pkgedit-wizard-create = 建立並開始
pkgedit-wizard-template = 起始範本
pkgedit-wizard-blank = 空白畫布
pkgedit-wizard-blank-desc = 帶清晰可見框體與文字的純淨起點
pkgedit-wizard-derive-mode = 建立方式
pkgedit-wizard-inherit = 繼承基礎皮膚（推薦）
pkgedit-wizard-inherit-desc = 自動關聯 base 與依賴，僅儲存你修改的屬性
pkgedit-wizard-copy = 獨立完整複製
pkgedit-wizard-copy-desc = 複製完整樣式與素材，不依賴原皮膚
pkgedit-wizard-display-name = 顯示名稱
pkgedit-wizard-display-name-ph = 我的皮膚
pkgedit-wizard-author = 作者
pkgedit-wizard-author-ph = 你的名字
pkgedit-wizard-license = 授權條款
pkgedit-wizard-license-custom = 自訂…
pkgedit-wizard-license-ph = 例如 CC-BY-4.0 或 All Rights Reserved
pkgedit-wizard-advanced-id = 進階：自訂套件 ID
pkgedit-wizard-id-auto = 自動產生的 ID

# 素材庫
pkgedit-assets-title = 素材庫
pkgedit-files-view-assets = 素材庫
pkgedit-files-view-code = 檔案與原始碼
pkgedit-assets-filter-all = 全部
pkgedit-assets-filter-images = 圖片
pkgedit-assets-filter-fonts = 字型
pkgedit-assets-filter-audio = 音訊
pkgedit-assets-filter-other = 其他
pkgedit-assets-unused-only = 僅顯示未使用
pkgedit-assets-search = 搜尋素材…
pkgedit-assets-none = 沒有符合目前篩選條件的素材。
pkgedit-assets-refs-count = { $count } 處引用
pkgedit-assets-unused-badge = 未使用
pkgedit-assets-apply-9slice = 設為對話框九宮格框體
pkgedit-assets-apply-decor = 新增為裝飾圖層
pkgedit-assets-apply-portrait = 設為角色立繪
pkgedit-assets-apply-cover = 設為封面圖
pkgedit-assets-apply-font-body = 設為正文字型
pkgedit-assets-apply-font-name = 設為名牌字型
pkgedit-assets-apply-font-accent = 設為強調字型
pkgedit-assets-font-specimen = Aa 永 123
pkgedit-assets-rename-label = 新路徑
pkgedit-assets-select-hint = 選擇一張素材卡片以檢視詳情與快捷操作。

# 套件資訊與三級發布流程
pkgedit-pkg-capture-cover = 擷取目前畫布作為封面
pkgedit-pkg-import-cover = 匯入封面圖片…
pkgedit-pkg-other-locales = 其他語言
pkgedit-pkg-base-none = 無（獨立皮膚）
pkgedit-pkg-tags-official = 分類標籤
pkgedit-pkg-tags-custom = 自訂標籤（逗號分隔）
pkgedit-pkg-created-today = 今天
pkgedit-pkg-advanced-section = 進階：套件能力與依賴
pkgedit-tag-classic = 經典
pkgedit-tag-streaming = 直播
pkgedit-tag-game = 遊戲
pkgedit-tag-retro = 復古
pkgedit-tag-cute = 可愛
pkgedit-tag-elegant = 優雅
pkgedit-tag-minimal = 極簡
pkgedit-publish-stage1 = 1. 發布前檢查清單
pkgedit-publish-stage2 = 2. 分發與保護等級
pkgedit-publish-stage3 = 3. 匯出安裝包
pkgedit-publish-locate-fix = 定位並修復
pkgedit-publish-warn-cover = 尚未設定封面圖
pkgedit-publish-warn-author = 尚未填寫作者名
pkgedit-publish-warn-license = 尚未填寫授權條款
pkgedit-publish-warn-unused = 套件內有 { $count } 個未引用的素材
pkgedit-publish-jump-assets = 前往素材庫檢視
pkgedit-publish-jump-package = 前往套件資訊填寫
pkgedit-publish-summary = 檢查通過 · { $files } 個檔案 · { $size }
pkgedit-tier-open-title = 公開分享（不簽章）
pkgedit-tier-open-desc = 不新增簽章，所有人都可以自由開啟與修改
pkgedit-tier-standard-title = 標準發布（推薦）
pkgedit-tier-standard-desc = 簽章保護 package.toml，保留樣式與素材可二創
pkgedit-tier-locked-title = 鎖定發行（防竄改）
pkgedit-tier-locked-desc = 簽章並鎖定清單、樣式與全部素材為唯讀
pkgedit-tier-apply-open = 設為公開分享
pkgedit-tier-apply-standard = 簽章為標準發布
pkgedit-tier-apply-locked = 簽章為鎖定發行
pkgedit-tier-active = 目前狀態
pkgedit-publish-advanced = 進階簽章選項
pkgedit-dependencies-none = 暫未宣告依賴。

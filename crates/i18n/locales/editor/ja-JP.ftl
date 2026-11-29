# Strings only NanaType Editor shows (feature `editor`).

## エディターウィンドウ
editor-app-title = NanaType エディター
editor-app-subtitle = NanaType パッケージの作成・編集・署名・デバッグを行います。書き出した .ntpkg は NanaType に読み込むと有効になります。
editor-data-dir = データフォルダー：{ $path }
editor-data-dir-open = 開く

# Package provenance and explicit script consent
pkgedit-title = パッケージエディター
pkgedit-intro = 変更は .ntpkg を書き出して読み込むまで下書きに留まります。
pkgedit-kind-skin = スキンのみ
pkgedit-kind-resources = リソースのみ
pkgedit-kind-lua = Lua のみ
pkgedit-kind-sounds = サウンドパックのみ
pkgedit-kind-mixed = 混在
pkgedit-id-placeholder = パッケージ ID（例: my.package）
pkgedit-new = 新規作成
pkgedit-open-file = .ntpkg を開く…
pkgedit-drafts = 下書き
pkgedit-drafts-none = 保存された下書きはまだありません。
pkgedit-open = 開く
pkgedit-discard = 下書きを破棄
pkgedit-discard-question = この下書きを完全に削除しますか？インストール済みのパッケージには影響しません。
pkgedit-edit = 編集
pkgedit-copy = 新しいパッケージとして複製
pkgedit-origin-new = 新規プロジェクト
pkgedit-origin-installed = インストール済みパッケージから開いた
pkgedit-origin-archive = ファイルから開いた
pkgedit-origin-copy = 派生コピー、元
pkgedit-derived-from = 派生元
pkgedit-derived-unsigned = 元の署名は削除済み。このコピーは元の作者を代表しません
pkgedit-unsaved = 未保存の変更があります
pkgedit-saved-state = 下書きを保存済み
pkgedit-not-stored = 変更なし
pkgedit-validating = バックグラウンドで検証中…
pkgedit-valid = エラーなし
pkgedit-errors = { $count } 件のエラー
pkgedit-save = 下書きを保存
pkgedit-revert = 前回の保存に戻す
pkgedit-export = .ntpkg を書き出す…
pkgedit-close = 閉じる
pkgedit-close-unsaved = 未保存の変更があります。閉じる前に下書きとして保存しますか？
pkgedit-close-save = 保存して閉じる
pkgedit-close-discard = 保存せずに閉じる
pkgedit-tab-files = ファイル
pkgedit-tab-package = パッケージ情報
pkgedit-tab-signing = 公開
pkgedit-tab-preview = プレビュー
pkgedit-import = 素材を読み込む…
pkgedit-remove = ファイルを削除
pkgedit-remove-question = このファイルを下書きから削除しますか？
pkgedit-read-only = 読み取り専用
pkgedit-format = 整形
pkgedit-search = ファイル内を検索
pkgedit-search-next = 次へ
pkgedit-search-none = 一致なし
pkgedit-no-file = 左のファイルを選んでください。
pkgedit-binary = ファイル情報
pkgedit-file-format = 形式
pkgedit-file-size = サイズ
pkgedit-file-dependency = 依存パッケージのファイル（読み取り専用）
pkgedit-data-declared = データとして宣言
pkgedit-problems = 問題
pkgedit-no-problems = 問題は見つかりません。
pkgedit-manifest-invalid = package.toml を解析できません。先に「ファイル」で修正してください。
pkgedit-manifest-protected = package.toml は署名で保護されているため閲覧のみです。変更するには派生コピーを作成してください。
pkgedit-version = バージョン
pkgedit-capabilities = 機能（スキンや Lua を有効にすると初期ファイルを追加）
pkgedit-dependencies-hint = 依存は「パッケージID@正確なバージョン」で記録し、追加するとインストール済みパッケージから下書きに同梱します。
pkgedit-group-basic = 基本情報
pkgedit-group-listing = 互換性と表示
pkgedit-capabilities-title = 機能
pkgedit-dependencies-title = 依存関係
pkgedit-dependency-add = インストール済みのパッケージを追加
pkgedit-data = 宣言済みデータ
pkgedit-data-none = データは宣言されていません。
pkgedit-pipelines = 処理パイプライン
pkgedit-pipelines-none = 処理パイプラインは宣言されていません。
pkgedit-data-missing = ファイルがありません
pkgedit-data-add = データを追加
pkgedit-data-id = データ ID
pkgedit-data-path = ファイルパス
pkgedit-data-format = 形式
pkgedit-data-version = 形式バージョン
pkgedit-data-constraints = JSON 制約
pkgedit-data-constraints-hint = JSON 制約は任意で、JSON データにのみ使います。例：{"{"}"type": "object", "required": ["items"]{"}"}。空欄なら制限しません。
pkgedit-entry-remove = 削除
pkgedit-entry-remove-question = この宣言を削除しますか？
pkgedit-pipeline-add = パイプラインを追加
pkgedit-pipeline-name = パイプライン名
pkgedit-pipeline-processor = プロセッサー
pkgedit-pipeline-inputs = 入力：データ ID（依存パッケージのデータは pkg:パッケージID/データID）、または別のパイプラインにつなぐ場合は パイプライン名.出力 を入力します。
pkgedit-pipeline-params = パラメーター（1 行に 名前 = 数値）
pkgedit-pipeline-outputs = 出力
pkgedit-pipeline-unknown = このプロセッサーは登録されていません。ソースで編集してください。
pkgedit-pipeline-broken = この宣言は解析できません。skin.toml で編集してください。
pkgedit-pipelines-no-skin = 処理パイプラインは skin.toml に書きます。スキン機能を有効にすると宣言できます。
pkgedit-skin-protected = skin.toml は署名で保護されているため閲覧のみです。変更するには派生コピーを作成してください。
pkgedit-seal-note = 署名は保護ファイルが署名時と一致することを示すだけで、作者の身元は証明しません。編集可能なファイルを変更しても署名は有効なままです。
pkgedit-key-load = このコンピューターの署名鍵を使う
pkgedit-key-none = このコンピューターにはまだ署名鍵がありません
pkgedit-key-create = 署名鍵を作成
pkgedit-key-fingerprint = 署名鍵のフィンガープリント
pkgedit-key-note = 秘密鍵はシステムの保護されたストレージ（macOS キーチェーン、Windows DPAPI）にのみ保存され、パッケージ、ログ、リソース API、プラグインプロセスには入りません。
pkgedit-protect = 保護するファイルを選んでください。package.toml は常に保護されます。署名後、保護ファイルは読み取り専用になり、ファイル一覧も固定されます。
pkgedit-sign = 署名
pkgedit-signed-own = このコンピューターの鍵で署名されています。署名を外して編集し、再度署名できます。
pkgedit-signed-other = 別の鍵で署名されています。保護ファイルは読み取り専用です。変更するには元の署名を外した派生コピーを作成してください。
pkgedit-unseal = 署名を外して編集
pkgedit-derive = 派生コピーを作成
pkgedit-derive-hint = 派生コピーは新しいパッケージ ID を使い、派生元を記録して署名を外します。
pkgedit-signing-title = 署名
pkgedit-key-title = このPCの署名鍵
pkgedit-protect-title = 保護するファイル
pkgedit-derive-title = 新しいパッケージとして複製…
pkgedit-derive-id = 新しいパッケージ ID
pkgedit-preview-none = このプロジェクトにはスキンがないか、まだ検証を通過していません。
pkgedit-debug-no-lua = このプロジェクトは Lua 機能を宣言していません。
pkgedit-debug-risk = デバッグでは下書きのスクリプトを独立したサンドボックスのワーカープロセスで実行します。受け取るのは送信したテストイベントだけで、結果はここにだけ表示されます。それでもスクリプトは誤解を招く内容を表示したりリソースを消費したりする可能性があります。確認済みのソースだけを実行してください。ファイルを編集するとスクリプトは停止し、再確認が必要です。
pkgedit-debug-trust = 現在のソースを確認し、デバッグプロセスでの実行を信頼します
pkgedit-debug-start = 開始
pkgedit-debug-stop = 停止
pkgedit-debug-clear = 結果を消去
pkgedit-debug-events = テストイベント
pkgedit-debug-send = 送信
pkgedit-debug-invalid-json = イベントは文字列の type フィールドを持つ JSON オブジェクトである必要があります。
pkgedit-debug-error = スクリプトエラー
pkgedit-debug-output = 返されたビュー
pkgedit-debug-waiting = スクリプトのビューを待っています…
pkgedit-debug-idle = スクリプトは実行されていません。
pkgedit-debug-log = ログ
pkgedit-saved = 下書きを保存しました
pkgedit-open-failed = プロジェクトを開けませんでした
pkgedit-exported = 書き出しました
pkgedit-export-failed = 書き出しに失敗しました
pkgedit-debug-locate = エラー箇所へ移動

pkgedit-undo = 元に戻す

pkgedit-redo = やり直す


pkgedit-recovery = 復元データがあります

pkgedit-recover = 復元

pkgedit-width = 幅

pkgedit-height = 高さ

pkgedit-simulate = NanaType の個人設定を再現

pkgedit-landscape = 横向き

pkgedit-portrait = 縦向き

pkgedit-narrow = 狭いウィンドウ

pkgedit-default-size = 既定サイズ

pkgedit-static = 静止

pkgedit-play = 再生

pkgedit-reduced = 動きを減らす

pkgedit-effects-off = 高度な効果をオフ

pkgedit-replay = 再再生

pkgedit-fit = 全体を表示

pkgedit-checker = 透明グリッド

pkgedit-white = 白い背景

pkgedit-dark = 暗い背景

pkgedit-speaker = サンプル話者

pkgedit-preview-stale = 現在の内容は検証未完了です。最後の有効なプレビューを表示します。

pkgedit-preview-size-error = 論理サイズ：幅 160–8192、高さ 96–8192


pkgedit-property-select = 宣言グループを選択

pkgedit-up = 上へ

pkgedit-add-property-hint = 名前と TOML 値で追加。グループはインラインテーブル、リストは配列。

pkgedit-property-name = フィールド名

pkgedit-add = 追加



pkgedit-inherit = 継承に戻す

pkgedit-unbind = パラメーターの関連付けを解除

pkgedit-bound-warning = 値はパラメーターに関連付けられています。置換前に解除してください。

pkgedit-accept-disk = ディスクの内容を採用

pkgedit-add-decor = 装飾を追加

pkgedit-base = 基本スキン



pkgedit-cover = カバー画像

pkgedit-description = 説明

pkgedit-disk-conflict = ディスクとの競合

pkgedit-duplicate = 要素を複製

pkgedit-event-sequence = イベント列（JSON 配列、最大 32 件）

pkgedit-file-target = 作成・移動先のパッケージ内パス

pkgedit-keep-local = ローカルの変更を保持

pkgedit-layer-down = 一つ下のレイヤーへ

pkgedit-layer-up = 一つ上のレイヤーへ

pkgedit-layout-base = 基本レイアウト

pkgedit-layout-rule = ブレークポイントルール

pkgedit-log-filter = ログを絞り込み

pkgedit-min-app = アプリの最低バージョン

pkgedit-name = 名前

pkgedit-new-file = テキストファイルを作成

pkgedit-open-directory = プロジェクトフォルダーを開く…

pkgedit-origin-directory = フォルダープロジェクト

pkgedit-reference-auto = 宣言内の参照・自動更新

pkgedit-reference-manual = プログラム内の参照・手動確認が必要

pkgedit-rename = 名前変更・移動


pkgedit-replace = ファイルを置換…

pkgedit-replace-all = すべて置換

pkgedit-replace-one = 現在の一致を置換

pkgedit-replacement = 置換後の文字列

pkgedit-save-copy = ローカルのコピーを別名保存…

pkgedit-search-previous = 前へ

pkgedit-tags = タグ（コンマ区切り）

pkgedit-unused-asset = 認識された参照はありません

pkgedit-tab-sounds = 効果音

pkgedit-add-responsive = 縦横レイアウトを作成

pkgedit-template = テンプレートを入力

pkgedit-property-exists = 未宣言のフィールド名を入力してください

pkgedit-reload-directory = フォルダープロジェクトを再読み込み

pkgedit-source-too-large = ソースが編集上限（1 MiB）を超えています。

pkgedit-layout-matched = 適用順序（後のレイヤーが上書き）

pkgedit-bind = パラメーターに関連付け

pkgedit-pending-forms = 先に未適用のフォーム変更を適用または破棄してください。

pkgedit-mode-design = デザイン
pkgedit-mode-data = データとパイプライン
pkgedit-mode-lua = Lua
pkgedit-project-menu = プロジェクトメニュー
pkgedit-toolbar = エディターツールバー
pkgedit-status = プロジェクトの状態
pkgedit-split-source = キャンバスの横にソースを表示
pkgedit-files-preview = ライブプレビューを表示
pkgedit-drawer-close = パネルを閉じる
pkgedit-custom-size = カスタムサイズ
pkgedit-stage-settings = キャンバス設定
pkgedit-stage-size = プレビューの論理サイズ（幅 × 高さ）
pkgedit-params-none = このスキンにはパラメーターがありません。
pkgedit-preview-params = プレビューのパラメーター
pkgedit-layers = レイヤー
pkgedit-canvas = キャンバス
pkgedit-inspector = インスペクター
pkgedit-add-field = フィールドを追加
pkgedit-section-reveal = ソースで表示
pkgedit-files-none = この種類のファイルはありません。
pkgedit-lua-sources = Lua ソース
pkgedit-sound-files = 音声ファイル
pkgedit-layer-dialogue = 会話ボックス
pkgedit-layer-nameplate = 名札
pkgedit-layer-portrait = アバター
pkgedit-layer-continue = 続行マーク
pkgedit-layer-text = 本文
pkgedit-layer-decor = 装飾
pkgedit-layer-history = 履歴
pkgedit-layer-chrome = クローム
pkgedit-layer-effects = エフェクト
pkgedit-layer-fonts = フォント
pkgedit-layer-materials = マテリアル
pkgedit-layer-mention = メンション
pkgedit-layer-params = パラメーター
pkgedit-layer-param_groups = パラメーターグループ
pkgedit-layer-presets = プリセット
pkgedit-layer-shaders = シェーダー
pkgedit-layer-sounds = 効果音
pkgedit-layer-responsive = レスポンシブ
pkgedit-layer-pipelines = パイプライン
pkgedit-layer-frame = フレーム
pkgedit-cover-none = カバーなし
pkgedit-data-select = 左でデータまたはパイプラインを選ぶか、+ で追加します。
pkgedit-debug-running = スクリプト実行中
pkgedit-debug-stopped = スクリプト停止中
pkgedit-debug-title = デバッグ
pkgedit-layout-target = 編集対象
pkgedit-pipeline-inputs-title = 入力
pkgedit-pipeline-params-title = パラメーター
pkgedit-problem-error = エラー
pkgedit-problem-warning = 警告
pkgedit-problems-more = ほか { $count } 件は表示していません
pkgedit-protect-all = すべて保護
pkgedit-protect-none = package.toml だけ保護
pkgedit-publish-check = 検証
pkgedit-seal-status = 署名の状態
pkgedit-side-toggle = サイドパネルの表示切替
pkgedit-sound-add-variant = バリエーションを追加
pkgedit-sound-advance = 次へ
pkgedit-sound-audition = 試聴
pkgedit-sound-effects = 名前付き効果音
pkgedit-sound-effects-hint = 本文の [se=名前] がここで宣言した効果音を鳴らします。
pkgedit-sound-lines = セリフのイベント
pkgedit-sound-none = なし
pkgedit-sound-open = セリフ開始
pkgedit-sound-se-add = 効果音を追加
pkgedit-sound-se-file = 音声を選ぶと追加します
pkgedit-sound-se-invalid = 効果音の名前は英数字と _ と - のみで、既存の名前と重複できません。
pkgedit-sound-se-name = 名前
pkgedit-sound-select = 左で音声ファイルを選ぶと試聴できます。
pkgedit-sound-typing = タイプ音
pkgedit-sound-typing-hint = 1 文字ごとにバリエーションから 1 つ再生します。下の値で音量、ピッチの揺れ、再生間隔を決めます。
pkgedit-sound-typing-none = タイプ音のバリエーションはまだありません。
pkgedit-sound-used = 使用しているイベント
pkgedit-stage-background = 背景
pkgedit-stage-sample = サンプルの話者とテキスト
pkgedit-stop = 停止
pkgedit-tab-close = タブを閉じる
pkgedit-volume = 試聴の音量
pkgedit-id = パッケージ ID
pkgedit-sound-volume = 音量
pkgedit-sound-pitch-jitter = ピッチの揺れ
pkgedit-sound-every-n = 何文字ごとに再生
pkgedit-sound-min-interval = 最小間隔（ミリ秒）
pkgedit-sound-skip-punct = 句読点をスキップ

## クリエイターモード・インスペクタ・ウィザード・素材・公開フロー
# 表示モードと共通操作
pkgedit-mode-artist = クリエイター
pkgedit-mode-developer = 開発者
pkgedit-tab-assets = アセット
pkgedit-inherited-parent = 親スキンから継承
pkgedit-restore-default = 継承値に戻す
pkgedit-raw-fields = 生フィールド
pkgedit-unknown-fields = その他のフィールド
pkgedit-opt-enable = 有効化
pkgedit-opt-remove = 削除
pkgedit-opt-edit = 編集
pkgedit-keep-pos = 表示位置を維持
pkgedit-link-edges = 4辺を連動
pkgedit-unit-px = px
pkgedit-unit-pct = %
pkgedit-add-item = 追加
pkgedit-remove-item = 削除
pkgedit-edit-nine-slice = 9スライス編集
pkgedit-import-asset = インポート
pkgedit-create-param = パラメータ作成
pkgedit-create-param-id = パラメータ ID
pkgedit-unbind-now = リテラル値に解除
pkgedit-param-bound-chip = バインド済
pkgedit-builtin-fonts = システムフォント
pkgedit-package-assets = パッケージ素材

# 9スライスエディタ
pkgedit-9s-title = 9スライスエディタ
pkgedit-9s-auto20 = 自動 20%
pkgedit-9s-zoom-fit = 全体
pkgedit-9s-preview-wide = 横長プレビュー (320×90)
pkgedit-9s-preview-narrow = 縦長プレビュー (140×120)
pkgedit-9s-no-image = 9スライスを編集するには画像を選択してください
pkgedit-9s-close = 閉じる

# グループ見出し
pkgedit-grp-basic = 基本設定
pkgedit-grp-layout = レイアウト・余白
pkgedit-grp-surface = 背景・塗り
pkgedit-grp-border = 枠線
pkgedit-grp-typography = 文字組み
pkgedit-grp-motion = モーション・表示
pkgedit-grp-effects = エフェクト・影
pkgedit-grp-advanced = 詳細設定

# 辺と角
pkgedit-edge-top = 上
pkgedit-edge-right = 右
pkgedit-edge-bottom = 下
pkgedit-edge-left = 左
pkgedit-corner-tl = 左上
pkgedit-corner-tr = 右上
pkgedit-corner-br = 右下
pkgedit-corner-bl = 左下

# カラーロール
pkgedit-role-box = ボックス
pkgedit-role-border = 枠線
pkgedit-role-accent = アクセント
pkgedit-role-text = 本文
pkgedit-role-name = 名前
pkgedit-role-name-text = 名前文字

# セクションとオプショナル設定
pkgedit-sec-box = ボックス
pkgedit-sec-reveal = 文字送り
pkgedit-sec-punct = 句読点の停止
pkgedit-sec-entrance = 入場アニメ
pkgedit-sec-reply = 返信引用
pkgedit-sec-sweep = 表面スイープ
pkgedit-sec-avatar = アバター
pkgedit-sec-chat = ライブチャット
pkgedit-opt-frame = 9スライス枠
pkgedit-opt-gradient = グラデーション
pkgedit-opt-shadow = ボックス影
pkgedit-opt-text-shadow = 文字の影
pkgedit-opt-stroke = 文字の縁取り
pkgedit-opt-tail = 吹き出ししっぽ
pkgedit-opt-responsive = レスポンシブルール
pkgedit-opt-fonts-latin = 欧文フォールバックフォント
pkgedit-opt-exit = 退場トランジション
pkgedit-opt-light = グリフ光彩
pkgedit-opt-scramble = 文字スクランブル
pkgedit-opt-decor-motion = 待機モーション
pkgedit-opt-typography = グリフ別タイポグラフィ
pkgedit-opt-name-plate = ネームピル
pkgedit-opt-panel = 履歴パネル
pkgedit-opt-title = パネルタイトル
pkgedit-opt-event = イベント行
pkgedit-opt-badge = 金額バッジ
pkgedit-opt-separator = 話者区切り線
pkgedit-opt-recede = 過去行のフェード

# フィールドラベル
pkgedit-field-appearance = 外観テーマ
pkgedit-field-accent = アクセント色
pkgedit-field-surface = サーフェス色
pkgedit-field-text-color = 文字色
pkgedit-field-fill-color = 塗りつぶし色
pkgedit-field-border-color = 枠線色
pkgedit-field-inner-border-color = 内枠線色
pkgedit-field-glow = 発光色
pkgedit-field-ring-color = リング色
pkgedit-field-name-color = 名前色
pkgedit-field-time-color = 時刻色
pkgedit-field-bubble-color = 吹き出し塗り色
pkgedit-field-icon-color = アイコン色
pkgedit-field-initial-color = 頭文字色
pkgedit-field-font-file = フォントファイル
pkgedit-field-font-families = フォントファミリー一覧
pkgedit-field-font-family = フォントファミリー
pkgedit-field-font-weight = 太さ
pkgedit-field-font-size = 文字サイズ
pkgedit-field-font-role = フォントロール
pkgedit-field-region = 領域サイズ
pkgedit-field-overscan = オーバースキャン
pkgedit-field-padding = 内側余白
pkgedit-field-padding-xy = 内側余白 (横 / 縦)
pkgedit-field-margin = 外側余白
pkgedit-field-inset = インセット
pkgedit-field-overflow = はみ出し処理
pkgedit-field-overflow-auto-ms = 自動ページ送り遅延
pkgedit-field-background = 背景色
pkgedit-field-width-fraction = 幅比率
pkgedit-field-radius = 角丸半径
pkgedit-field-radii = 四隅の角丸
pkgedit-field-contour = 輪郭プリセット
pkgedit-field-border-width = 枠線幅
pkgedit-field-border-widths = 四辺の線幅
pkgedit-field-border-style = 枠線種別
pkgedit-field-inner-border-width = 内枠線幅
pkgedit-field-ring-width = リング幅
pkgedit-field-glow-blur = 発光ぼかし
pkgedit-field-shadows = 影リスト
pkgedit-field-material = マテリアル
pkgedit-field-border-material = 枠線マテリアル
pkgedit-field-shader = シェーダー
pkgedit-field-side = 配置辺
pkgedit-field-tail-at = 位置
pkgedit-field-tail-length = しっぽの長さ
pkgedit-field-tail-lean = 先端の傾き
pkgedit-field-tail-shadow = 影をミラー
pkgedit-field-width = 幅
pkgedit-field-height = 高さ
pkgedit-field-line-height = 行高さ
pkgedit-field-letter-spacing = 字間
pkgedit-field-align = 配置
pkgedit-field-visible = 表示
pkgedit-field-enabled = 有効
pkgedit-field-anchor = アンカー
pkgedit-field-offset = オフセット
pkgedit-field-rotate = 回転角
pkgedit-field-opacity = 不透明度
pkgedit-field-size = サイズ
pkgedit-field-image = 画像
pkgedit-field-image-size = 画像サイズ
pkgedit-field-variants = 表情差分マップ
pkgedit-field-glyph = 記号文字
pkgedit-field-motion = モーション
pkgedit-field-bob-px = 揺れ幅
pkgedit-field-period-s = 周期
pkgedit-field-frames = フレーム数
pkgedit-field-fps = FPS
pkgedit-field-base-ms = 基本遅延
pkgedit-field-cjk-factor = CJK 係数
pkgedit-field-space-ms = 空白遅延
pkgedit-field-comma-ms = 読点停止
pkgedit-field-stop-ms = 句点停止
pkgedit-field-ellipsis-ms = 三点リーダー停止
pkgedit-field-entrance = 入場効果
pkgedit-field-scope = 対象範囲
pkgedit-field-duration-ms = 再生時間
pkgedit-field-ease = イージング
pkgedit-field-intensity = 強度
pkgedit-field-alphabet = 置換文字セット
pkgedit-field-interval-ms = 切替間隔
pkgedit-field-entrance-ms = 入場時間 (ms)
pkgedit-field-exit-hold-ms = 退場待機 (ms)
pkgedit-field-exit-ms = 退場時間 (ms)
pkgedit-field-layer = レイヤー
pkgedit-field-when = 表示条件
pkgedit-field-motif = モチーフ
pkgedit-field-amplitude = 振幅
pkgedit-field-phase = 位相
pkgedit-field-aspect-ratio = アスペクト比
pkgedit-field-max-fraction = 最大比率
pkgedit-field-min-window = 最小ウィンドウ
pkgedit-field-polygon = 多角形頂点
pkgedit-field-responsive-rules = ブレークポイントルール
pkgedit-field-slice = スライス境界
pkgedit-field-scale = 倍率
pkgedit-field-slice-fill = 中央を塗りつぶす
pkgedit-field-slice-repeat = 辺を繰り返す
pkgedit-field-layout-inset = 余白を確保
pkgedit-field-gradient-kind = グラデーション種別
pkgedit-field-angle = 角度
pkgedit-field-center = 中心
pkgedit-field-circle = 正円
pkgedit-field-gradient-stops = カラーストップ
pkgedit-field-dx = オフセット X
pkgedit-field-dy = オフセット Y
pkgedit-field-blur = ぼかし
pkgedit-field-history-layout = 行レイアウト
pkgedit-field-group-speakers = 連続する話者をまとめる
pkgedit-field-hide-latest = 現在の発話を隠す
pkgedit-field-gap = 行間隔
pkgedit-field-row-padding = 行内側余白
pkgedit-field-column-inset = 列インセット
pkgedit-field-name-weight = 名前の太さ
pkgedit-field-name-width = 名前列幅
pkgedit-field-name-format = 名前書式
pkgedit-field-time-size = 時刻サイズ
pkgedit-field-time-seconds = 秒を表示
pkgedit-field-avatar-shape = アバター形状
pkgedit-field-title-text = タイトル文字
pkgedit-field-text-scale = 文字倍率
pkgedit-field-event-layout = イベントレイアウト
pkgedit-field-price-color = 金額の色適用先
pkgedit-field-fade = 端をフェード
pkgedit-field-recede-step = 減衰ステップ
pkgedit-field-recede-floor = 最小不透明度
pkgedit-field-show-avatar = アバターを表示
pkgedit-field-initial-scale = 頭文字倍率
pkgedit-field-speaker-initial = 頭文字のみ話者色
pkgedit-field-glyph-scales = 文字別倍率
pkgedit-field-shake-px = 揺れ振幅
pkgedit-field-shake-hz = 揺れ周波数
pkgedit-field-wave-px = 波振幅
pkgedit-field-wave-period = 波周期
pkgedit-field-jump-px = ジャンプ高さ
pkgedit-field-jump-period = ジャンプ周期
pkgedit-field-pulse-amount = パルス量
pkgedit-field-pulse-period = パルス周期
pkgedit-field-flicker-amount = 点滅量
pkgedit-field-flicker-hz = 点滅周波数
pkgedit-field-rainbow-period = 虹色周期
pkgedit-field-screen-shake-px = 画面揺れ
pkgedit-field-contrast-guard = コントラスト保護

# 列挙オプション
pkgedit-enum-light = ライト
pkgedit-enum-dark = ダーク
pkgedit-enum-scroll = スクロール
pkgedit-enum-clip = クリップ
pkgedit-enum-page = ページ送り
pkgedit-enum-ticker = ティッカー
pkgedit-enum-solid = 実線
pkgedit-enum-dashed = 破線
pkgedit-enum-dotted = 点線
pkgedit-enum-start = 先頭
pkgedit-enum-center = 中央
pkgedit-enum-end = 末尾
pkgedit-enum-none = なし
pkgedit-enum-bob = 上下揺れ
pkgedit-enum-blink = 点滅
pkgedit-enum-pulse = パルス
pkgedit-enum-fade = フェード
pkgedit-enum-pop = ポップ
pkgedit-enum-slide-up = 上スライド
pkgedit-enum-slide-left = 左スライド
pkgedit-enum-slide-right = 右スライド
pkgedit-enum-drop = ドロップ
pkgedit-enum-stamp = スタンプ
pkgedit-enum-unfold = 展開
pkgedit-enum-tilt = チルト
pkgedit-enum-glyph = 1文字ごと
pkgedit-enum-text = 行全体
pkgedit-enum-below = 枠の下
pkgedit-enum-above = 枠の上
pkgedit-enum-always = 常に表示
pkgedit-enum-speaker = 話者あり時
pkgedit-enum-display = 表示枠のみ
pkgedit-enum-body = 本文
pkgedit-enum-name = 名前
pkgedit-enum-accent = アクセント
pkgedit-enum-float = 浮遊
pkgedit-enum-breathe = 呼吸
pkgedit-enum-linear = 線形
pkgedit-enum-radial = 放射
pkgedit-enum-circle = 円形
pkgedit-enum-square = 正方形
pkgedit-enum-stack = 縦積み
pkgedit-enum-inline = インライン
pkgedit-enum-smooth = スムーズ
pkgedit-enum-gentle = ジェントル
pkgedit-enum-overshoot = オーバーシュート
pkgedit-enum-bubble = バブル
pkgedit-enum-card = カード
pkgedit-enum-notice = 通知
pkgedit-enum-fill = 塗り
pkgedit-enum-border = 枠線
pkgedit-enum-badge = バッジ

# 輪郭プリセット
pkgedit-contour-rounded = 角丸
pkgedit-contour-orbit = オービット
pkgedit-contour-hud = HUD
pkgedit-contour-parchment = 羊皮紙
pkgedit-contour-cinema = シネマ
pkgedit-contour-rpg = RPG
pkgedit-contour-slant = 斜めカット
pkgedit-contour-cloud = クラウド
pkgedit-contour-chat = チャット
pkgedit-contour-comic = コミック
pkgedit-contour-terminal = ターミナル
pkgedit-contour-pixel = ピクセル
pkgedit-contour-sakura = 桜
pkgedit-contour-ink = 墨
pkgedit-contour-ribbon = リボン
pkgedit-contour-seal = 封蝋

# モチーフプリセット
pkgedit-motif-rose = バラ
pkgedit-motif-moon = 月
pkgedit-motif-leaf = 葉
pkgedit-motif-jellyfish = クラゲ
pkgedit-motif-lantern = 提灯
pkgedit-motif-citrus-slice = 柑橘スライス
pkgedit-motif-orbit = 軌道
pkgedit-motif-sparkle = きらめき
pkgedit-motif-blossom = 花房
pkgedit-motif-petal = 花びら
pkgedit-motif-flourish = 飾り線
pkgedit-motif-rays = 放射光
pkgedit-motif-halftone = ハーフトーン
pkgedit-motif-fold = 折り目
pkgedit-motif-circuit = 回路
pkgedit-motif-paper = 紙片

# クリエイター向け診断メッセージ
pkgedit-diag-missing-asset = 参照されている画像またはフォントファイルが見つかりません。再選択またはインポートしてください
pkgedit-diag-invalid-color = 色の形式が無効です。カラーピッカーまたは #RRGGBB 形式で指定してください
pkgedit-diag-font-error = フォント設定またはフォントファイルを読み込めません。有効なフォントを選択してください
pkgedit-diag-nine-slice = 9スライスの境界が画像サイズを超えているか無効です。9スライスエディタで調整してください
pkgedit-diag-shader = シェーダーまたはマテリアルにエラーがあります。適用先やソースを確認してください
pkgedit-diag-dependency = ベーススキンまたは依存バージョンを解決できません。パッケージ情報で再選択してください
pkgedit-diag-out-of-range = 値が許容範囲外です。有効な範囲内に調整してください
pkgedit-diag-syntax = 設定の構文エラーです。該当セクションを確認してください

# デザインツリー・装飾プリセット・拡張効果・キャンバス
pkgedit-tree-dialogue = 会話枠
pkgedit-tree-history = 履歴
pkgedit-tree-global = グローバル外観
pkgedit-tree-extended = 拡張設定
pkgedit-tree-modified = ローカル変更あり
pkgedit-layer-box = 枠と背景
pkgedit-layer-tail = 吹き出ししっぽ
pkgedit-layer-reveal = 表示・アニメーション
pkgedit-layer-reply = 返信引用
pkgedit-layer-sweep = スイープ光
pkgedit-layer-param_checks = コントラスト検査
pkgedit-decor-add-image = 画像装飾
pkgedit-decor-add-motif = 内蔵モチーフ
pkgedit-decor-add-text = テキスト / 記号
pkgedit-decor-add-shape = 図形
pkgedit-decor-layer-above = 枠の前面
pkgedit-decor-layer-below = 枠の背面
pkgedit-decor-toggle-layer = 前面・背面を切替
pkgedit-decor-pick-image = パッケージ内画像を選択
pkgedit-decor-text-prompt = 記号または短いラベル（8文字以内）
pkgedit-ext-shaders = プリセットシェーダー効果
pkgedit-ext-materials = プリセットマテリアル
pkgedit-ext-params = ユーザーパラメータ・プリセット
pkgedit-ext-apply = 適用
pkgedit-ext-shader-target = 適用先
pkgedit-ext-material-target = マテリアル適用先
pkgedit-ext-save-preset = 現在のパラメータをプリセット保存
pkgedit-ext-preset-id = プリセット ID
pkgedit-ext-preset-name = プリセット表示名
pkgedit-ext-add-param = 新規パラメータ
pkgedit-ext-param-id = パラメータ ID
pkgedit-ext-param-type = 種類
pkgedit-ext-param-default = 初期値
pkgedit-ext-static-fallback = 静的フォールバック
pkgedit-fx-sparkle-particles = きらめく粒子
pkgedit-fx-breathing-glow = ブリージンググロー
pkgedit-fx-scanline-crt = CRT 走査線
pkgedit-fx-hologram-shimmer = ホログラムシマー
pkgedit-fx-sakura-drift = 桜ボケ漂流
pkgedit-fx-soft-vignette = ソフトビネット
pkgedit-fx-neon-pulse = ネオンパルス
pkgedit-mat-paper-grain = 紙質グレイン
pkgedit-mat-frosted-grain = すりガラス
pkgedit-mat-foil-sheen = フォイル光沢
pkgedit-mat-pencil-tooth = 色鉛筆タッチ
pkgedit-mat-metallic-ink = メタリックインク
pkgedit-mat-ink-dissolve = インクディゾルブ
pkgedit-mat-scan-reveal = スキャン表示
pkgedit-stage-scenario = テストシナリオ
pkgedit-scenario-standard = 標準セリフ
pkgedit-scenario-long = 長い名前と複数行テスト
pkgedit-scenario-no-speaker = 話者なし
pkgedit-scenario-reply = 返信引用と @ メンション
pkgedit-scenario-portrait = 立ち絵表情差分
pkgedit-scenario-history = 履歴イベント一覧
pkgedit-scenario-custom = カスタムテキスト
pkgedit-greenscreen = OBS グリーンバック
pkgedit-layout-auto = 書き込み層を自動選択
pkgedit-layout-overridden = このサイズでは { $layer } に上書きされています
pkgedit-layout-switch-to = { $layer } に切り替え

# ランチャー＆2ステップ作成ウィザード
pkgedit-launcher-new-btn = 新規パッケージ…
pkgedit-launcher-my-packages = マイパッケージ
pkgedit-launcher-builtin-skins = ビルトインスキン
pkgedit-launcher-search = インストール済みパッケージを検索…
pkgedit-launcher-filter-all = すべて
pkgedit-launcher-create-from = これをもとに作成…
pkgedit-launcher-no-matches = 条件に一致するパッケージがありません。
pkgedit-wizard-title = 新規パッケージウィザード
pkgedit-wizard-step1 = ステップ 1：作成する種類を選択
pkgedit-wizard-step2 = ステップ 2：テンプレートと詳細
pkgedit-wizard-goal-skin = スキンを作成
pkgedit-wizard-goal-skin-desc = 外観・枠・フォント・立ち絵・エフェクト（クリエイターモード）
pkgedit-wizard-goal-sounds = サウンドパックを作成
pkgedit-wizard-goal-sounds-desc = タイピング音・会話音・効果音
pkgedit-wizard-goal-resources = 素材・フォントパックを作成
pkgedit-wizard-goal-resources-desc = 再利用可能なフォント・画像・データファイル
pkgedit-wizard-goal-plugin = 開発者プラグイン
pkgedit-wizard-goal-plugin-desc = Lua スクリプトとデータパイプライン（開発者モード）
pkgedit-wizard-dev-variant = プラグイン構成
pkgedit-wizard-next = 次へ
pkgedit-wizard-back = 戻る
pkgedit-wizard-create = 作成して開始
pkgedit-wizard-template = スターターテンプレート
pkgedit-wizard-blank = 空白キャンバス
pkgedit-wizard-blank-desc = 見やすい基本ボックス付きの空白テンプレート
pkgedit-wizard-derive-mode = 開始方法
pkgedit-wizard-inherit = ベースを継承（推奨）
pkgedit-wizard-inherit-desc = base と依存を自動設定し、変更点のみを保存
pkgedit-wizard-copy = スタンドアロン複製
pkgedit-wizard-copy-desc = すべての素材とスタイルを独立したパッケージに複製
pkgedit-wizard-display-name = 表示名
pkgedit-wizard-display-name-ph = マイスキン
pkgedit-wizard-author = 作者
pkgedit-wizard-author-ph = あなたの名前
pkgedit-wizard-license = ライセンス
pkgedit-wizard-license-custom = カスタム…
pkgedit-wizard-license-ph = 例: CC-BY-4.0
pkgedit-wizard-advanced-id = 詳細：パッケージ ID を手動指定
pkgedit-wizard-id-auto = 自動生成 ID

# アセットライブラリ
pkgedit-assets-title = アセットライブラリ
pkgedit-files-view-assets = アセット
pkgedit-files-view-code = ファイルとコード
pkgedit-assets-filter-all = すべて
pkgedit-assets-filter-images = 画像
pkgedit-assets-filter-fonts = フォント
pkgedit-assets-filter-audio = 音声
pkgedit-assets-filter-other = その他
pkgedit-assets-unused-only = 未使用のみ
pkgedit-assets-search = アセットを検索…
pkgedit-assets-none = 条件に一致するアセットがありません。
pkgedit-assets-refs-count = { $count } 件の参照
pkgedit-assets-unused-badge = 未使用
pkgedit-assets-apply-9slice = ダイアログ9スライス枠に設定
pkgedit-assets-apply-decor = 装飾レイヤーに追加
pkgedit-assets-apply-portrait = 立ち絵に設定
pkgedit-assets-apply-cover = カバー画像に設定
pkgedit-assets-apply-font-body = 本文フォントに設定
pkgedit-assets-apply-font-name = 名前フォントに設定
pkgedit-assets-apply-font-accent = アクセントフォントに設定
pkgedit-assets-font-specimen = Aa 永 123
pkgedit-assets-rename-label = 新しいパス
pkgedit-assets-select-hint = アセットカードを選択すると詳細と操作が表示されます。

# パッケージ情報＆3段階公開フロー
pkgedit-pkg-capture-cover = 現在のキャンバスをカバーに保存
pkgedit-pkg-import-cover = カバー画像をインポート…
pkgedit-pkg-other-locales = その他の言語
pkgedit-pkg-base-none = なし（独立スキン）
pkgedit-pkg-tags-official = カテゴリタグ
pkgedit-pkg-tags-custom = カスタムタグ（カンマ区切り）
pkgedit-pkg-created-today = 今日
pkgedit-pkg-advanced-section = 詳細：機能と依存関係
pkgedit-tag-classic = クラシック
pkgedit-tag-streaming = 配信
pkgedit-tag-game = ゲーム
pkgedit-tag-retro = レトロ
pkgedit-tag-cute = キュート
pkgedit-tag-elegant = エレガント
pkgedit-tag-minimal = ミニマル
pkgedit-publish-stage1 = 1. 公開前チェックリスト
pkgedit-publish-stage2 = 2. 配布と保護レベル
pkgedit-publish-stage3 = 3. パッケージをエクスポート
pkgedit-publish-locate-fix = 場所を開いて修正
pkgedit-publish-warn-cover = カバー画像が未設定です
pkgedit-publish-warn-author = 作者名が未入力です
pkgedit-publish-warn-license = ライセンスが未入力です
pkgedit-publish-warn-unused = 未使用のアセットが { $count } 件あります
pkgedit-publish-jump-assets = アセットで確認
pkgedit-publish-jump-package = パッケージ情報で編集
pkgedit-publish-summary = 準備完了 · { $files } ファイル · { $size }
pkgedit-tier-open-title = オープン共有（署名なし）
pkgedit-tier-open-desc = 署名なしで共有し、誰でも自由に編集できます
pkgedit-tier-standard-title = 標準公開（推奨）
pkgedit-tier-standard-desc = package.toml を署名保護し、スタイルは改変可能にします
pkgedit-tier-locked-title = ロック公開（改ざん防止）
pkgedit-tier-locked-desc = マニフェスト・スタイル・全アセットを署名でロックします
pkgedit-tier-apply-open = オープン共有にする
pkgedit-tier-apply-standard = 標準公開として署名
pkgedit-tier-apply-locked = ロック公開として署名
pkgedit-tier-active = 現在の状態
pkgedit-publish-advanced = 詳細な署名オプション
pkgedit-dependencies-none = 依存関係はまだ宣言されていません。

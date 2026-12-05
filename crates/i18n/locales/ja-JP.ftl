# Shared UI strings (nanatype-frame).

## エディター
editor-placeholder = ここにセリフを入力… @ で視聴者、/ でマーカーと演出
editor-source-placeholder = [b]マークアップ[/b]で編集できます。例：[shake]わっ！[/shake][wait=500]
editor-source-label = マークアップのソース
editor-label = セリフ
marker-wait = 間 { $ms }ms
marker-pause = 待機
marker-pause-auto = 待 { $ms }ms
marker-page = 改ページ
marker-sound = 音 { $name }
marker-expression = 表情 { $name }
marker-portrait = 立ち絵 { $name }
marker-shake = 揺れ
marker-vts = VTS { $name }

## スキン
skins-builtin = 内蔵
skins-preview-name = ナナ

## ウィンドウ
windows-input = 入力ウィンドウ
windows-display = 表示ウィンドウ
windows-history = 履歴
display-placeholder = セリフはここに表示されます · ウィンドウをロックするとこの枠は消えます
history-placeholder = 履歴はここに表示されます · ウィンドウをロックするとこの枠は消えます
danmaku-placeholder = コメントはまだありません

## 共通
common-cancel = キャンセル

# Chat panel
history-role-host = 配信者
history-role-viewer = 視聴者
history-search = 履歴を検索
history-search-close = 検索を閉じる
history-search-placeholder = 内容または名前

# Skin preview editor
skin-edit-invalid = 有効な数値と16進数の色を入力してください。空欄はスキンの既定値です。
skin-preview-loading = プレビューを読み込み中…
skin-edit-sample = こんにちは、NanaType！文字サイズと折り返しのテストです。Hello, world! 0123456789
    2行目：幅や高さ、フォント、行間を調整できます。
# History preview, oldest first: host, grouped follow-up, long host line,
# viewer, grouped viewer line, long name, host quoting the viewer, gift, membership.
skin-edit-history-host = こんにちは！今日の配信へようこそ。
skin-edit-history-host-more = [b]フォント、色、行間[/b]は別々に調整できます。たとえば[color=#c45c26]強調[/color]。[ruby=なな]ナナ[/ruby] [at=1001 name="アキラ"] [emote=wave alt="手を振る"]
skin-edit-history-long = 狭いウィンドウでの折り返し、名前、時刻を確認するための長いメッセージです。Hello! 0123456789
skin-edit-history-viewer-name = ミオ
skin-edit-history-viewer = 配信者さん、今日のスキンがきれい！
skin-edit-history-viewer-more = 続けて送ったメッセージは上の行とまとまります。
skin-edit-history-long-body = 長い名前の横にも本文、時刻、折り返しの余白が要ります。0123456789
skin-edit-history-reply = 了解。この返信は先ほどの視聴者メッセージを引用します。
skin-edit-history-fan-name = ホシ
skin-edit-history-gift = ハート ×10 を贈りました
skin-edit-history-captain-name = 艦長アラン
skin-edit-history-member = 艦長に加入しました
skin-edit-long-name = 狭いウィンドウを確認する長い名前 NanaType
packages-refresh = 再読み込み
packages-installed = インストール済み
packages-none = パッケージはまだありません。インポートしてスキン・リソース・機能を追加できます。
packages-none-filtered = 条件に合うパッケージはありません。
packages-enabled = 有効
packages-disabled = 無効
packages-kind-skin = スキン
packages-kind-resources = 共有素材
packages-kind-function = 機能プラグイン
packages-kind-sounds = サウンドパック
packages-kind-stickers = スタンプパック

# Package provenance and explicit script consent
package-author = 作者
package-created-at = 制作日
package-licensed-to = 許諾先
package-license = ライセンス
package-signature-valid = 署名検証済み（作者本人の認証なし）
package-protected-files = 保護ファイル
package-unsigned = 未署名：出所と完全性は署名で確認されていません
package-integrity-failed = 完全性の検証失敗、読み込み拒否
package-source-builtin = 内蔵
package-source-third-party = サードパーティからのインポート
package-source-collab = コラボ
package-third-party-warning = このパッケージは外部から読み込まれ、出所は確認されていません。信頼できる作者のパッケージだけを導入し、機能パッケージは有効にする前にスクリプトを確認してください。
package-data-source = 出典
package-data-license = ライセンス
package-data-protected = 署名の保護対象
package-data-unprotected = 署名の保護対象外

# Shared skin parameter controls
skin-params-title = スキンのオプション
skin-params-hint = このスキンが用意した外観の設定です。スキン全体に適用されます。
skin-params-default = デフォルト
skin-params-invalid-number = 数値を入力してください
skin-params-out-of-range = { $min }～{ $max } の範囲で指定してください
skin-params-invalid-color = #RRGGBB 形式で指定してください
skin-params-invalid-option = 選択肢にない値です
skin-params-text-too-long = { $max } 文字以内で入力してください
skin-params-text-empty = 空にはできません
skin-params-text-control = 改行や制御文字は使えません
skin-params-contrast = { $foreground } と { $background } のコントラスト比は { $ratio }:1 です。{ $min }:1 以上を推奨します
skin-shader-failed = スキンシェーダーの描画に失敗しました：{ $detail }

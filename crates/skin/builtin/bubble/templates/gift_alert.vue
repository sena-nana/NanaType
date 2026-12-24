<script setup>
defineMeta({
  name: { "zh-CN": "礼物感谢弹窗（气泡）", "zh-TW": "禮物感謝彈窗（氣泡）", "en-US": "Thank-you alert (Bubble)", "ja-JP": "ギフトお礼アラート（バブル）" },
  description: {
    "zh-CN": "收到付费礼物、上舰或醒目留言后弹出几秒的感谢卡片",
    "zh-TW": "收到付費禮物、上艦或醒目留言後彈出幾秒的感謝卡片",
    "en-US": "Pops up for a few seconds after a paid gift, membership or Super Chat",
    "ja-JP": "有料ギフト・メンバー加入・スーパーチャットの後に数秒表示されます",
  },
  overrides: "nanatype.gift_alert",
  default_size: [440, 104],
  overscan: 12,
  fit: "scale",
});

defineParams({
  title: {
    type: "text",
    default: "THANK YOU!",
    name: { "zh-CN": "标题", "zh-TW": "標題", "en-US": "Title", "ja-JP": "タイトル" },
  },
  show_avatar: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示头像", "zh-TW": "顯示頭像", "en-US": "Show avatar", "ja-JP": "アイコンを表示" },
  },
  include_gift: {
    type: "bool",
    default: true,
    name: { "zh-CN": "付费礼物时弹出", "zh-TW": "付費禮物時彈出", "en-US": "Alert on paid gifts", "ja-JP": "有料ギフトで表示" },
  },
  include_member: {
    type: "bool",
    default: true,
    name: { "zh-CN": "上舰时弹出", "zh-TW": "上艦時彈出", "en-US": "Alert on memberships", "ja-JP": "メンバー加入で表示" },
  },
  include_superchat: {
    type: "bool",
    default: true,
    name: { "zh-CN": "醒目留言时弹出", "zh-TW": "醒目留言時彈出", "en-US": "Alert on Super Chats", "ja-JP": "スーパーチャットで表示" },
  },
  show_message: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示留言内容", "zh-TW": "顯示留言內容", "en-US": "Show the message", "ja-JP": "メッセージを表示" },
  },
});

definePresets({
  all: {
    name: { "zh-CN": "全部感谢", "zh-TW": "全部感謝", "en-US": "Everything", "ja-JP": "すべて" },
    order: 1,
    values: { include_gift: true, include_member: true, include_superchat: true },
  },
  members: {
    name: { "zh-CN": "只感谢上舰", "zh-TW": "只感謝上艦", "en-US": "Memberships only", "ja-JP": "メンバーのみ" },
    order: 2,
    values: { include_gift: false, include_member: true, include_superchat: false },
  },
});
</script>

<template>
  <Row v-if="chat.latest.fresh && ((chat.latest.kind == 'gift' && param.include_gift) || (chat.latest.kind == 'member' && param.include_member) || (chat.latest.kind == 'superchat' && param.include_superchat) || chat.latest.kind == 'paid')" class="root" gap="22" align="center" justify="start">
    <NanaAvatar
      v-if="param.show_avatar && chat.latest.has_avatar"
      class="face"
      :src="chat.latest.avatar"
      :name="chat.latest.user"
      size="76"
    />
    <NanaFrame class="card">
      <Row class="stack" gap="10" align="center" justify="start">
        <Col class="who" gap="2" align="start" justify="center">
          <Text role="meta" color="text_muted" max-lines="1">{{ param.title }}</Text>
          <Text class="full-w" role="heading" size="20" max-lines="1" ellipsis>{{ chat.latest.user }}</Text>
          <Text
            v-if="param.show_message && chat.latest.has_text"
            class="full-w"
            role="caption"
            max-lines="1"
            ellipsis
          >{{ chat.latest.text }}</Text>
        </Col>
        <NanaBadge variant="reply" class="reply">
          <Text class="amount" role="heading" color="surface" size="24" max-lines="1">{{ chat.latest.amount }}</Text>
        </NanaBadge>
      </Row>
    </NanaFrame>
  </Row>
</template>

<style scoped>
.root {
  width: fill;
  height: fill;
  padding: 4px 6px 8px 6px;
}
.card {
  height: fill;
  flex-grow: 1;
  flex-shrink: 1;
  padding: 8px 0px 8px 18px;
}
.stack {
  width: fill;
  height: fill;
}
.who {
  flex-grow: 1;
  flex-shrink: 1;
}
.full-w {
  width: fill;
}
.amount {
  flex-shrink: 0;
}
.face {
  flex-shrink: 0;
}
.reply {
  flex-shrink: 0;
  margin: 0px -6px 0px 0px;
  padding: 8px 18px 4px 18px;
}
</style>

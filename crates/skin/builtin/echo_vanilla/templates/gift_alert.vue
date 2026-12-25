<script setup>
defineMeta({
  name: { "zh-CN": "礼物感谢弹窗（Echo 原版）", "zh-TW": "禮物感謝彈窗（Echo 原版）", "en-US": "Thank-you alert (Echo Vanilla)", "ja-JP": "ギフトお礼アラート（Echo オリジナル）" },
  description: {
    "zh-CN": "收到付费礼物、上舰或醒目留言后弹出几秒的感谢卡片",
    "zh-TW": "收到付費禮物、上艦或醒目留言後彈出幾秒的感謝卡片",
    "en-US": "Pops up for a few seconds after a paid gift, membership or Super Chat",
    "ja-JP": "有料ギフト・メンバー加入・スーパーチャットの後に数秒表示されます",
  },
  overrides: "nanatype.gift_alert",
  default_size: [440, 104],
  overscan: 10,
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
  <NanaFrame
    v-if="chat.latest.fresh && ((chat.latest.kind == 'gift' && param.include_gift) || (chat.latest.kind == 'member' && param.include_member) || (chat.latest.kind == 'superchat' && param.include_superchat) || chat.latest.kind == 'paid')"
    class="card"
  >
    <NanaCard variant="bar" class="back" />
    <Row class="stack" gap="24" align="center">
      <Image v-if="param.show_avatar && chat.latest.has_avatar" class="portrait" :src="chat.latest.avatar" fit="cover" />
      <Col v-if="!param.show_avatar || !chat.latest.has_avatar" class="edge"></Col>
      <Col class="grow" gap="2" align="start" justify="center">
        <Text class="full-w" role="heading" size="18" max-lines="1" ellipsis>{{ chat.latest.user }}</Text>
        <Col class="inner" gap="3" align="start">
          <Text v-if="param.show_message && chat.latest.has_text" class="full-w" role="heading" size="21" max-lines="1" ellipsis>{{ chat.latest.text }}</Text>
          <Text role="meta" size="13" color="text_muted" max-lines="1">{{ param.title }}</Text>
        </Col>
      </Col>
      <Text class="fix" role="heading" size="30" max-lines="1">{{ chat.latest.amount }}</Text>
    </Row>
  </NanaFrame>
</template>

<style scoped>
.card {
  width: fill;
  height: fill;
  padding: 0px;
}
.full-w {
  width: fill;
}
.grow {
  flex-grow: 1;
  flex-shrink: 1;
}
.fix {
  flex-shrink: 0;
}
.back {
  position: absolute;
  inset: 0px;
  padding: 0px;
}
.edge {
  width: 1px;
  height: 1px;
  flex-shrink: 0;
}
.stack {
  width: fill;
  height: fill;
  padding: 2px 26px 0px 0px;
}
.portrait {
  width: 102px;
  height: fill;
  flex-shrink: 0;
  overflow: hidden;
}
.inner {
  width: fill;
  padding: 0px 0px 0px 14px;
}
</style>

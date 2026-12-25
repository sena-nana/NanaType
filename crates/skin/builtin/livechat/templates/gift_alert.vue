<script setup>
defineMeta({
  name: { "zh-CN": "礼物感谢弹窗（直播弹幕）", "zh-TW": "禮物感謝彈窗（直播彈幕）", "en-US": "Thank-you alert (Live chat)", "ja-JP": "ギフトお礼アラート（ライブチャット）" },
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
  <NanaFrame
    v-if="chat.latest.fresh && ((chat.latest.kind == 'gift' && param.include_gift) || (chat.latest.kind == 'member' && param.include_member) || (chat.latest.kind == 'superchat' && param.include_superchat) || chat.latest.kind == 'paid')"
    class="card"
  >
    <Col class="back" justify="center">
      <NanaCard variant="banner" class="banner" />
    </Col>
    <Row class="stack" gap="16" align="center" justify="start">
      <Col v-if="param.show_avatar && chat.latest.has_avatar" class="seat" align="center" justify="center">
        <NanaCard variant="halo" class="halo" />
        <NanaAvatar
          class="face"
          :src="chat.latest.avatar"
          :name="chat.latest.user"
          size="74"
        />
      </Col>
      <Col class="who" gap="2" align="start" justify="center">
        <Text role="custom:banner_sub" max-lines="1">{{ param.title }}</Text>
        <Text class="full-w" role="custom:banner" size="22" max-lines="1" ellipsis>{{ chat.latest.user }}</Text>
        <Text
          v-if="param.show_message && chat.latest.has_text && (chat.latest.kind != 'gift' || chat.latest.num == 1)"
          class="full-w"
          role="custom:banner_sub"
          max-lines="1"
          ellipsis
        >{{ chat.latest.text }}</Text>
      </Col>
      <Text class="amount" role="custom:banner" size="23" max-lines="1">{{ chat.latest.amount }}</Text>
      <Text v-if="chat.latest.num != 0 && chat.latest.num != 1" class="amount" role="custom:combo" size="42" max-lines="1">×{{ chat.latest.num }}</Text>
    </Row>
  </NanaFrame>
</template>

<style scoped>
.card {
  width: fill;
  height: fill;
  padding: 0px 26px 0px 8px;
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
.back {
  position: absolute;
  top: 0px;
  left: -8px;
  right: -26px;
  bottom: 0px;
}
.banner {
  width: fill;
  height: 76px;
  padding: 0px;
}
.seat {
  position: relative;
  width: 86px;
  height: 86px;
  flex-shrink: 0;
}
.halo {
  position: absolute;
  top: 0px;
  left: 0px;
  width: 86px;
  height: 86px;
  padding: 0px;
}
</style>

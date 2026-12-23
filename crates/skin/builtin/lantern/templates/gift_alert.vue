<script setup>
defineMeta({
  name: { "zh-CN": "礼物感谢弹窗（灯笼绸带）", "zh-TW": "禮物感謝彈窗（燈籠綢帶）", "en-US": "Thank-you alert (lantern ribbon)", "ja-JP": "ギフトお礼アラート（灯籠と飾り布）" },
  description: {
    "zh-CN": "收到付费礼物、上舰或醒目留言后弹出几秒的感谢卡片",
    "zh-TW": "收到付費禮物、上艦或醒目留言後彈出幾秒的感謝卡片",
    "en-US": "Pops up for a few seconds after a paid gift, membership or Super Chat",
    "ja-JP": "有料ギフト・メンバー加入・スーパーチャットの後に数秒表示されます",
  },
  overrides: "nanatype.gift_alert",
  default_size: [470, 170],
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
  <Col v-if="chat.latest.fresh && ((chat.latest.kind == 'gift' && param.include_gift) || (chat.latest.kind == 'member' && param.include_member) || (chat.latest.kind == 'superchat' && param.include_superchat) || chat.latest.kind == 'paid')" class="fill">
    <NanaCard variant="ribbon" class="ga-ribbon" />
    <Row class="ga-row" gap="0" align="start" justify="start">
      <NanaCard variant="bare" class="ga-lantern">
        <NanaCard variant="globe" class="back" />
        <Col class="ga-hole">
          <NanaAvatar
            v-if="param.show_avatar && chat.latest.has_avatar"
            :src="chat.latest.avatar"
            :name="chat.latest.user"
            size="56"
          />
        </Col>
      </NanaCard>
      <Col class="ga-text" gap="1" align="start" justify="center">
        <Text role="meta" color="text" max-lines="1">{{ param.title }}</Text>
        <Row class="full-w" gap="10" align="center" justify="start">
          <Text class="ga-user" role="heading" max-lines="1" ellipsis>{{ chat.latest.user }}</Text>
          <NanaBadge variant="coin" :text="chat.latest.amount" />
        </Row>
        <Text
          v-if="param.show_message && chat.latest.has_text"
          class="full-w"
          role="caption"
          color="text"
          max-lines="1"
          ellipsis
        >{{ chat.latest.text }}</Text>
      </Col>
    </Row>
  </Col>
</template>

<style scoped>
.back {
  position: absolute;
  inset: 0px;
}
.fill {
  width: fill;
  height: fill;
}
.full-w {
  width: fill;
}
.grow {
  flex-grow: 1;
  flex-shrink: 1;
}
.ga-ribbon {
  position: absolute;
  inset: 36px 12px 66px 70px;
  height: 92px;
}
.ga-row {
  width: fill;
  height: 170px;
  padding: 0px 62px 0px 0px;
}
.ga-lantern {
  width: 116px;
  min-width: 116px;
  height: 170px;
  padding: 0px;
}
.ga-hole {
  width: 116px;
  height: 170px;
  padding: 41px 30px 0px 30px;
}
.ga-text {
  width: fill;
  flex-grow: 1;
  height: 92px;
  margin: 24px 0px 0px 0px;
  padding: 0px 0px 0px 14px;
}
.ga-user {
  flex-shrink: 1;
}
</style>

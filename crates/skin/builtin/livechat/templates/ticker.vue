<script setup>
defineMeta({
  name: { "zh-CN": "支持者跑马灯（直播弹幕）", "zh-TW": "支持者跑馬燈（直播彈幕）", "en-US": "Supporter ticker (Live chat)", "ja-JP": "サポーターティッカー（ライブチャット）" },
  description: {
    "zh-CN": "横向滚动显示最近的醒目留言、礼物和上舰",
    "zh-TW": "橫向捲動顯示最近的醒目留言、禮物和上艦",
    "en-US": "Scrolls the latest Super Chats, gifts and memberships sideways",
    "ja-JP": "最近のスパチャ・ギフト・メンバー加入を横スクロール表示",
  },
  overrides: "nanatype.ticker",
  default_size: [900, 64],
  overscan: 10,
  fit: "scale",
});

defineParams({
  label: {
    type: "text",
    order: 1,
    default: "感谢支持",
    allow_empty: true,
    name: { "zh-CN": "标签", "zh-TW": "標籤", "en-US": "Label", "ja-JP": "ラベル" },
  },
  speed: {
    type: "number",
    order: 2,
    default: 80,
    min: 10,
    max: 400,
    step: 10,
    unit: "px/s",
    name: { "zh-CN": "滚动速度", "zh-TW": "捲動速度", "en-US": "Scroll speed", "ja-JP": "スクロール速度" },
  },
  size: {
    type: "number",
    order: 3,
    default: 17,
    min: 12,
    max: 40,
    step: 1,
    name: { "zh-CN": "字号", "zh-TW": "字號", "en-US": "Text size", "ja-JP": "文字サイズ" },
  },
  rightward: {
    type: "bool",
    order: 4,
    default: false,
    name: { "zh-CN": "向右滚动", "zh-TW": "向右捲動", "en-US": "Scroll rightward", "ja-JP": "右へスクロール" },
  },
  show_avatar: {
    type: "bool",
    order: 5,
    default: true,
    name: { "zh-CN": "显示头像", "zh-TW": "顯示頭像", "en-US": "Show avatars", "ja-JP": "アイコンを表示" },
  },
});
</script>

<template>
  <NanaFrame v-if="chat.has_supporters" class="ticker-bar">
    <Row class="ticker-row" gap="12" align="center">
      <NanaBadge v-if="param.label" variant="live" class="ticker-label">
        <Text role="custom:onair" :size="param.size" max-lines="1">{{ param.label }}</Text>
      </NanaBadge>
      <Marquee class="ticker-marquee" :speed="param.speed" gap="64" :reverse="param.rightward">
        <template
          v-for="sup in chat.supporters"
          :key="sup.at_ms"
          direction="row"
          gap="14"
          max-items="12"
        >
          <NanaBadge variant="pill" class="pill">
            <Row gap="8" align="center">
              <NanaAvatar
                v-if="param.show_avatar && sup.has_avatar"
                :src="sup.avatar"
                :name="sup.user"
                size="26"
              />
              <Text role="body" :size="param.size" max-lines="1">{{ sup.user }}</Text>
              <Text role="body" color="accent" :size="param.size" max-lines="1">{{ sup.amount }}</Text>
            </Row>
          </NanaBadge>
        </template>
      </Marquee>
    </Row>
  </NanaFrame>
</template>

<style scoped>
.ticker-bar {
  width: fill;
  height: fill;
  padding: 4px 4px;
}
.ticker-row {
  width: fill;
  height: fill;
}
.ticker-label {
  flex-shrink: 0;
  padding: 5px 15px;
}
.ticker-marquee {
  flex-grow: 1;
}
.pill {
  padding: 4px 16px 4px 5px;
}
</style>

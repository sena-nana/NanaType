<script setup>
defineMeta({
  name: { "zh-CN": "支持者跑马灯（Echo 气泡）", "zh-TW": "支持者跑馬燈（Echo 氣泡）", "en-US": "Supporter ticker (Echo Bubble)", "ja-JP": "サポーターティッカー（Echo バブル）" },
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
  <NanaFrame v-if="chat.has_supporters" class="card">
    <Row class="row" gap="16" align="center">
      <NanaBadge v-if="param.label" variant="pill" class="tag">
        <Text role="body" color="text_muted" :size="param.size" max-lines="1">{{ param.label }}</Text>
      </NanaBadge>
      <Marquee class="grow" :speed="param.speed" gap="18" :reverse="param.rightward">
        <template
          v-for="sup in chat.supporters"
          :key="sup.at_ms"
          direction="row"
          gap="18"
          max-items="12"
        >
          <NanaBadge variant="pill" class="pill">
            <Row gap="10" align="center">
              <NanaAvatar v-if="param.show_avatar && sup.has_avatar" :src="sup.avatar" :name="sup.user" size="26" />
              <Text role="body" :size="param.size" max-lines="1">{{ sup.user }}</Text>
              <Text role="body" :size="param.size" max-lines="1">{{ sup.amount }}</Text>
            </Row>
          </NanaBadge>
        </template>
      </Marquee>
    </Row>
  </NanaFrame>
</template>

<style scoped>
.card {
  width: fill;
  height: fill;
  padding: 0px;
}
.grow {
  flex-grow: 1;
  flex-shrink: 1;
}
.row {
  width: fill;
  height: fill;
  padding: 4px 4px 8px 2px;
}
.tag {
  padding: 7px 18px;
  flex-shrink: 0;
}
.pill {
  padding: 5px 18px 5px 8px;
  margin: 0px 5px 6px 0px;
}
</style>

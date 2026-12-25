<script setup>
defineMeta({
  name: { "zh-CN": "支持者跑马灯（机器学习）", "zh-TW": "支持者跑馬燈（機器學習）", "en-US": "Supporter ticker (Machine Learning)", "ja-JP": "サポーターティッカー（機械学習）" },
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
    <NanaCard variant="net" class="net" />
    <Row class="ticker-row" gap="12" align="center">
      <Text
        v-if="param.label"
        class="ticker-label"
        role="heading"
        color="accent"
        :size="param.size"
        max-lines="1"
      >{{ param.label }}</Text>
      <Marquee class="ticker-marquee" :speed="param.speed" gap="64" :reverse="param.rightward">
        <template
          v-for="sup in chat.supporters"
          :key="sup.at_ms"
          direction="row"
          gap="28"
          max-items="12"
        >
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
        </template>
      </Marquee>
    </Row>
  </NanaFrame>
</template>

<style scoped>
.ticker-bar {
  width: fill;
  height: fill;
  padding: 6px 20px;
}
.ticker-row {
  width: fill;
  height: fill;
}
.ticker-label {
  flex-shrink: 0;
}
.ticker-marquee {
  flex-grow: 1;
}
.net {
  position: absolute;
  top: -18px;
  right: -36px;
  width: 240px;
  height: 100px;
  padding: 0px;
}
</style>

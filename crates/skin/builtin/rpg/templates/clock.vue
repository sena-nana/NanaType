<script setup>
defineMeta({
  name: { "zh-CN": "时钟（RPG）", "zh-TW": "時鐘（RPG）", "en-US": "Clock (RPG)", "ja-JP": "時計（RPG）" },
  description: {
    "zh-CN": "显示当前时间、日期和本场直播时长",
    "zh-TW": "顯示目前時間、日期和本場直播時長",
    "en-US": "The time, the date and how long you have been live",
    "ja-JP": "現在時刻・日付・配信時間を表示",
  },
  overrides: "nanatype.clock",
  default_size: [300, 130],
  overscan: 10,
  fit: "scale",
});

defineParams({
  show_seconds: {
    type: "bool",
    default: false,
    name: { "zh-CN": "显示秒", "zh-TW": "顯示秒", "en-US": "Show seconds", "ja-JP": "秒を表示" },
  },
  show_date: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示日期", "zh-TW": "顯示日期", "en-US": "Show the date", "ja-JP": "日付を表示" },
  },
  show_session: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示直播时长", "zh-TW": "顯示直播時長", "en-US": "Show time live", "ja-JP": "配信時間を表示" },
  },
  session_label: {
    type: "text",
    default: "已直播",
    allow_empty: true,
    name: { "zh-CN": "时长前缀", "zh-TW": "時長前綴", "en-US": "Time live label", "ja-JP": "配信時間のラベル" },
  },
  time_size: {
    type: "number",
    default: 44,
    min: 20,
    max: 120,
    step: 1,
    name: { "zh-CN": "时间字号", "zh-TW": "時間字號", "en-US": "Time size", "ja-JP": "時間のサイズ" },
  },
});
</script>

<template>
  <NanaFrame class="card">
    <Col class="stack" gap="6" align="start" justify="center">
      <Text v-if="!param.show_seconds" role="heading" :size="param.time_size" max-lines="1">{{ clock.time }}</Text>
      <Text v-else role="heading" :size="param.time_size" max-lines="1">{{ clock.time_seconds }}</Text>
      <Row gap="14" align="center" justify="start">
        <Text v-if="param.show_date" role="meta" color="text_muted">{{ clock.date }}</Text>
        <Text v-if="param.show_session" role="meta" color="accent">{{ param.session_label }} {{ clock.session_ms | mm:ss }}</Text>
      </Row>
    </Col>
    <NanaCard v-if="!param.show_seconds" variant="window" class="scene">
      <NanaCard variant="night" class="night" />
    </NanaCard>
  </NanaFrame>
</template>

<style scoped>
.card {
  width: fill;
  height: fill;
  padding: 10px 22px;
}
.stack {
  width: fill;
  height: fill;
}
.scene {
  position: absolute;
  top: 7px;
  right: -6px;
  width: 104px;
  height: 98px;
  padding: 7px;
}
.night {
  width: fill;
  height: fill;
}
</style>

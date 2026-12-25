<script setup>
defineMeta({
  name: { "zh-CN": "时钟（蜡笔画）", "zh-TW": "時鐘（蠟筆畫）", "en-US": "Clock (Crayon)", "ja-JP": "時計（クレヨン画）" },
  description: {
    "zh-CN": "显示当前时间、日期和本场直播时长",
    "zh-TW": "顯示目前時間、日期和本場直播時長",
    "en-US": "The time, the date and how long you have been live",
    "ja-JP": "現在時刻・日付・配信時間を表示",
  },
  overrides: "nanatype.clock",
  default_size: [360, 190],
  overscan: 30,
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
        <Text v-if="param.show_date" role="meta" size="13" color="text_muted">{{ clock.date }}</Text>
        <Text v-if="param.show_session" role="meta" size="13" color="accent">{{ param.session_label }} {{ clock.session_ms | mm:ss }}</Text>
      </Row>
    </Col>
    <NanaCard v-if="!param.show_seconds" variant="sunny" class="sunny" />
  </NanaFrame>
</template>

<style scoped>
.card {
  width: fill;
  height: fill;
  padding: 10px 24px;
}
.stack {
  width: fill;
  height: fill;
}
.sunny {
  position: absolute;
  top: -38px;
  right: -36px;
  width: 118px;
  height: 136px;
  padding: 0px;
}
</style>

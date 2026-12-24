<script setup>
defineMeta({
  name: { "zh-CN": "时钟（终端）", "zh-TW": "時鐘（終端）", "en-US": "Clock (Terminal)", "ja-JP": "時計（ターミナル）" },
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
    <Col class="stack" gap="4" align="start" justify="center">
      <Text v-if="!param.show_seconds" role="heading" :size="param.time_size" max-lines="1">{{ clock.time }}</Text>
      <Text v-else role="heading" :size="param.time_size" max-lines="1">{{ clock.time_seconds }}</Text>
      <Row gap="14" align="center" justify="start">
        <Text v-if="param.show_date" role="meta" color="text_muted">{{ clock.date }}</Text>
        <Text v-if="param.show_session" role="meta" color="accent">{{ param.session_label }} {{ clock.session_ms | mm:ss }}</Text>
      </Row>
    </Col>
    <NanaCard v-if="!param.show_seconds" variant="scope" class="scope" />
    <NanaCard variant="bar" class="bar">
      <Text role="meta" size="11" color="text_muted" max-lines="1">uptime</Text>
    </NanaCard>
  </NanaFrame>
</template>

<style scoped>
.card {
  width: fill;
  height: fill;
  margin: 9px 11px 1px 1px;
  padding: 26px 18px 6px 18px;
}
.stack {
  width: fill;
  height: fill;
}
.scope {
  position: absolute;
  top: 3px;
  right: -8px;
  width: 84px;
  height: 84px;
}
.bar {
  position: absolute;
  top: -25px;
  left: -17px;
  right: -17px;
  height: 20px;
  padding: 3px 10px 3px 38px;
}
</style>

<script setup>
defineMeta({
  name: { "zh-CN": "时钟（直播弹幕）", "zh-TW": "時鐘（直播彈幕）", "en-US": "Clock (Live chat)", "ja-JP": "時計（ライブチャット）" },
  description: {
    "zh-CN": "显示当前时间、日期和本场直播时长",
    "zh-TW": "顯示目前時間、日期和本場直播時長",
    "en-US": "The time, the date and how long you have been live",
    "ja-JP": "現在時刻・日付・配信時間を表示",
  },
  overrides: "nanatype.clock",
  default_size: [300, 130],
  overscan: 18,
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
  tag: {
    type: "text",
    default: "● LIVE",
    allow_empty: true,
    name: { "zh-CN": "角标文字", "zh-TW": "角標文字", "en-US": "Tag", "ja-JP": "タグの文字" },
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
    <NanaCard variant="wave" class="wave" />
    <Col class="stack" gap="4" align="start" justify="center">
      <Text v-if="!param.show_seconds" role="heading" :size="param.time_size" max-lines="1">{{ clock.time }}</Text>
      <Text v-else role="heading" :size="param.time_size" max-lines="1">{{ clock.time_seconds }}</Text>
      <Row gap="14" align="center" justify="start">
        <Text v-if="param.show_date" role="meta" size="13" color="text_muted">{{ clock.date }}</Text>
        <Text v-if="param.show_session" role="meta" size="13" color="accent">{{ param.session_label }} {{ clock.session_ms | mm:ss }}</Text>
      </Row>
    </Col>
    <NanaBadge v-if="param.tag != ''" variant="live" class="tag">
      <Text role="custom:onair" max-lines="1">{{ param.tag }}</Text>
    </NanaBadge>
  </NanaFrame>
</template>

<style scoped>
.card {
  width: fill;
  height: fill;
  padding: 10px 24px 24px 24px;
}
.stack {
  width: fill;
  height: fill;
}
.wave {
  position: absolute;
  left: -23px;
  right: -23px;
  bottom: -23px;
  height: 30px;
  padding: 0px;
}
.tag {
  position: absolute;
  top: -14px;
  right: -16px;
  padding: 3px 11px;
}
</style>

<script setup>
defineMeta({
  name: { "zh-CN": "倒计时（终端）", "zh-TW": "倒數計時（終端）", "en-US": "Countdown (Terminal)", "ja-JP": "カウントダウン（ターミナル）" },
  description: {
    "zh-CN": "大号倒计时与进度条，时间到时显示提示",
    "zh-TW": "大字倒數與進度條，時間到時顯示提示",
    "en-US": "A big countdown with a bar, and a line when time is up",
    "ja-JP": "大きなカウントダウンとバー。時間切れで案内を表示",
  },
  overrides: "nanatype.countdown",
  default_size: [320, 180],
  overscan: 10,
  fit: "scale",
});

defineParams({
  done_text: {
    type: "text",
    default: "时间到！",
    name: { "zh-CN": "结束文字", "zh-TW": "結束文字", "en-US": "Time's up text", "ja-JP": "終了時の文字" },
  },
  show_bar: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示进度条", "zh-TW": "顯示進度條", "en-US": "Show the bar", "ja-JP": "バーを表示" },
  },
  hide_when_idle: {
    type: "bool",
    default: false,
    name: { "zh-CN": "未开始时隐藏", "zh-TW": "未開始時隱藏", "en-US": "Hide until started", "ja-JP": "開始まで隠す" },
  },
  time_size: {
    type: "number",
    default: 52,
    min: 24,
    max: 120,
    step: 1,
    name: { "zh-CN": "时间字号", "zh-TW": "時間字號", "en-US": "Time size", "ja-JP": "時間のサイズ" },
  },
});
</script>

<template>
  <NanaFrame v-if="stream.countdown.active || !param.hide_when_idle" class="card">
    <Col class="stack" gap="6" align="start" justify="center">
      <Text
        v-if="stream.countdown.has_label"
        role="meta"
        color="text_muted"
        max-lines="1"
        ellipsis
      >{{ stream.countdown.label }}</Text>
      <Text v-if="!stream.countdown.done" role="heading" :size="param.time_size" max-lines="1">{{ stream.countdown.remaining_ms | mm:ss }}</Text>
      <Text v-else role="heading" size="40" color="accent" max-lines="1" ellipsis>{{ param.done_text }}</Text>
    </Col>
    <Col v-if="param.show_bar" class="corner" align="end" justify="center">
      <NanaProgress variant="mem" class="mem" :value="stream.countdown.progress" thickness="136" />
    </Col>
    <NanaCard variant="bar" class="bar">
      <Text role="meta" size="11" color="text_muted" max-lines="1">free -s 1</Text>
    </NanaCard>
  </NanaFrame>
</template>

<style scoped>
.card {
  width: fill;
  height: fill;
  margin: 9px 11px 1px 1px;
  padding: 28px 22px 8px 22px;
}
.stack {
  width: fill;
  height: fill;
}
.corner {
  position: absolute;
  inset: -6px -8px -8px 0px;
}
.mem {
  width: 92px;
}
.bar {
  position: absolute;
  top: -27px;
  left: -21px;
  right: -21px;
  height: 20px;
  padding: 3px 10px 3px 38px;
}
</style>

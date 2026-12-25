<script setup>
defineMeta({
  name: { "zh-CN": "倒计时（十四行诗）", "zh-TW": "倒數計時（十四行詩）", "en-US": "Countdown (Sonnet)", "ja-JP": "カウントダウン（ソネット）" },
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
    default: 72,
    min: 24,
    max: 120,
    step: 1,
    name: { "zh-CN": "时间字号", "zh-TW": "時間字號", "en-US": "Time size", "ja-JP": "時間のサイズ" },
  },
});
</script>

<template>
  <NanaFrame v-if="stream.countdown.active || !param.hide_when_idle" class="card">
    <Col class="stack" gap="0" align="start" justify="center">
      <Row gap="14" align="center" justify="start">
        <Text
          v-if="stream.countdown.has_label"
          role="meta"
          color="text_muted"
          max-lines="1"
          ellipsis
        >{{ stream.countdown.label }}</Text>
        <NanaProgress v-if="param.show_bar" variant="fourteen" class="lines" :value="stream.countdown.progress" thickness="12" />
      </Row>
      <Text v-if="!stream.countdown.done" light class="time" role="heading" :size="param.time_size" max-lines="1">{{ stream.countdown.remaining_ms | mm:ss }}</Text>
      <Text v-else light role="heading" size="36" color="accent" max-lines="1" ellipsis>{{ param.done_text }}</Text>
      <NanaProgress v-if="param.show_bar" variant="verse" class="verse" :value="stream.countdown.progress" thickness="80" />
    </Col>
  </NanaFrame>
</template>

<style scoped>
.card {
  width: fill;
  height: fill;
  padding: 6px 4px 6px 16px;
}
.stack {
  width: fill;
  height: fill;
}
.lines {
  width: 150px;
  flex-shrink: 0;
}
.time {
  margin: -6px 0px -20px 0px;
}
.verse {
  width: 300px;
  margin: -4px 0px 0px -6px;
}
</style>

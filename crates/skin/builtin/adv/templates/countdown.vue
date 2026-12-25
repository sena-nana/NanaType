<script setup>
defineMeta({
  name: { "zh-CN": "倒计时（ADV）", "zh-TW": "倒數計時（ADV）", "en-US": "Countdown (ADV)", "ja-JP": "カウントダウン（ADV）" },
  description: {
    "zh-CN": "大号倒计时与进度条，时间到时显示提示",
    "zh-TW": "大字倒數與進度條，時間到時顯示提示",
    "en-US": "A big countdown with a bar, and a line when time is up",
    "ja-JP": "大きなカウントダウンとバー。時間切れで案内を表示",
  },
  overrides: "nanatype.countdown",
  default_size: [332, 224],
  overscan: 16,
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
    default: 46,
    min: 24,
    max: 120,
    step: 1,
    name: { "zh-CN": "时间字号", "zh-TW": "時間字號", "en-US": "Time size", "ja-JP": "時間のサイズ" },
  },
});
</script>

<template>
  <NanaFrame v-if="stream.countdown.active || !param.hide_when_idle" class="card">
    <Col v-if="param.show_bar" class="back" justify="center">
      <Col class="film">
        <NanaProgress variant="leader" class="wide" :value="stream.countdown.progress" thickness="216" />
      </Col>
    </Col>
    <Col v-if="param.show_bar" class="back" justify="center">
      <Col class="corner" align="start" justify="start">
        <Text
          v-if="stream.countdown.has_label"
          class="label"
          role="meta"
          color="text_muted"
          max-lines="1"
          ellipsis
        >{{ stream.countdown.label }}</Text>
      </Col>
    </Col>
    <Col class="stack" align="center" justify="center">
      <Text
        v-if="stream.countdown.has_label && !param.show_bar"
        class="plain"
        role="meta"
        color="text_muted"
        max-lines="1"
        ellipsis
      >{{ stream.countdown.label }}</Text>
      <Text v-if="!stream.countdown.done" role="heading" :size="param.time_size" max-lines="1">{{ stream.countdown.remaining_ms | mm:ss }}</Text>
      <Text v-else role="heading" size="26" max-lines="1" ellipsis>{{ param.done_text }}</Text>
    </Col>
  </NanaFrame>
</template>

<style scoped>
.card {
  width: fill;
  height: fill;
  padding: 0px;
}
.stack {
  width: fill;
  height: fill;
}
.back {
  position: absolute;
  top: -12px;
  left: -14px;
  right: -14px;
  bottom: -12px;
}
.film {
  width: fill;
  height: 216px;
}
.corner {
  width: fill;
  height: 216px;
  padding: 24px 30px;
}
.wide {
  width: fill;
}
.label {
  max-width: 72px;
}
.plain {
  max-width: 200px;
}
</style>

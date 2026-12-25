<script setup>
defineMeta({
  name: { "zh-CN": "倒计时（蜡笔画）", "zh-TW": "倒數計時（蠟筆畫）", "en-US": "Countdown (Crayon)", "ja-JP": "カウントダウン（クレヨン画）" },
  description: {
    "zh-CN": "大号倒计时与进度条，时间到时显示提示",
    "zh-TW": "大字倒數與進度條，時間到時顯示提示",
    "en-US": "A big countdown with a bar, and a line when time is up",
    "ja-JP": "大きなカウントダウンとバー。時間切れで案内を表示",
  },
  overrides: "nanatype.countdown",
  default_size: [344, 212],
  overscan: 18,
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
    <Row class="stack" gap="4" align="center" justify="start">
      <Col class="words" gap="8" align="start" justify="center">
        <Text
          v-if="stream.countdown.has_label"
          role="meta" size="13"
          color="text_muted"
          max-lines="1"
          ellipsis
        >{{ stream.countdown.label }}</Text>
        <Text v-if="!stream.countdown.done" role="heading" :size="param.time_size" max-lines="1">{{ stream.countdown.remaining_ms | mm:ss }}</Text>
        <Text v-else role="heading" size="26" color="accent" max-lines="1" ellipsis>{{ param.done_text }}</Text>
      </Col>
      <Col v-if="param.show_bar" class="seat" align="center" justify="start">
        <NanaProgress variant="bow" class="bow" :value="stream.countdown.progress" thickness="78" />
        <NanaCard variant="clouds" class="clouds" />
      </Col>
    </Row>
  </NanaFrame>
</template>

<style scoped>
.card {
  width: fill;
  height: fill;
  padding: 14px 4px 14px 24px;
}
.stack {
  width: fill;
  height: fill;
}
.words {
  flex-grow: 1;
  flex-shrink: 1;
  height: fill;
}
.seat {
  position: relative;
  width: 158px;
  height: 98px;
  flex-shrink: 0;
}
.bow {
  width: 152px;
}
.clouds {
  position: absolute;
  top: 52px;
  left: -11px;
  width: 188px;
  height: 46px;
  padding: 0px;
}
</style>

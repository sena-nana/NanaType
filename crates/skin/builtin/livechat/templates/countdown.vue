<script setup>
defineMeta({
  name: { "zh-CN": "倒计时（直播弹幕）", "zh-TW": "倒數計時（直播彈幕）", "en-US": "Countdown (Live chat)", "ja-JP": "カウントダウン（ライブチャット）" },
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
    <Row class="stack" gap="14" align="center" justify="start">
      <Col class="words" gap="8" align="start" justify="center">
        <Text
          v-if="stream.countdown.has_label"
          role="meta" size="13"
          color="text_muted"
          max-lines="1"
          ellipsis
        >{{ stream.countdown.label }}</Text>
        <Text v-if="!stream.countdown.done" role="heading" :size="param.time_size" max-lines="1">{{ stream.countdown.remaining_ms | mm:ss }}</Text>
        <Text v-else role="heading" size="30" color="accent" max-lines="1" ellipsis>{{ param.done_text }}</Text>
      </Col>
      <Col v-if="param.show_bar" class="seat" align="center" justify="center">
        <NanaProgress variant="dial" class="dial" :value="stream.countdown.progress" thickness="132" />
        <Image
          v-if="dialogue.has_portrait"
          class="face"
          :src="dialogue.portrait"
          fit="cover"
          radius="999"
        />
        <NanaBadge v-if="!stream.countdown.done" variant="live" class="tag">
          <Text role="custom:onair" max-lines="1">SOON</Text>
        </NanaBadge>
        <NanaBadge v-else variant="live" class="tag">
          <Text role="custom:onair" max-lines="1">● LIVE</Text>
        </NanaBadge>
      </Col>
    </Row>
  </NanaFrame>
</template>

<style scoped>
.card {
  width: fill;
  height: fill;
  padding: 12px 14px 12px 24px;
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
  width: 132px;
  height: 132px;
  flex-shrink: 0;
}
.dial {
  width: 132px;
}
.face {
  position: absolute;
  top: 22px;
  left: 22px;
  width: 88px;
  height: 88px;
  overflow: hidden;
}
.tag {
  position: absolute;
  bottom: -4px;
  left: 34px;
  padding: 3px 11px;
}
</style>

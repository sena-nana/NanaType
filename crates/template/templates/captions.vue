<script setup>
defineMeta({
  name: {
    "zh-CN": "语音字幕",
    "zh-TW": "語音字幕",
    "en-US": "Speech captions",
    "ja-JP": "音声字幕",
  },
  description: {
    "zh-CN": "把语音输入实时显示为字幕，说完后停留数秒再消失",
    "zh-TW": "把語音輸入即時顯示為字幕，說完後停留數秒再消失",
    "en-US": "Shows speech input as live captions that fade a few seconds after you stop",
    "ja-JP": "音声入力をリアルタイム字幕として表示し、話し終えて数秒後に消えます",
  },
  default_size: [900, 120],
  overscan: 10,
  fit: "scale",
});

defineParams({
  size: {
    type: "number",
    default: 30,
    min: 16,
    max: 72,
    step: 1,
    name: { "zh-CN": "字号", "zh-TW": "字號", "en-US": "Text size", "ja-JP": "文字サイズ" },
  },
  show_panel: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示底板", "zh-TW": "顯示底板", "en-US": "Show backdrop", "ja-JP": "背景を表示" },
  },
});
</script>

<template>
  <Col v-if="stream.caption.active" class="captions-root" align="center" justify="end">
    <NanaFrame v-if="param.show_panel" class="captions-panel">
      <Col class="full-w" align="center">
        <Text
          v-if="!stream.caption.partial"
          role="heading"
          :size="param.size"
          align="center"
          max-lines="2"
          ellipsis
        >{{ stream.caption.text }}</Text>
        <Text
          v-else
          role="heading"
          :size="param.size"
          color="text_muted"
          align="center"
          max-lines="2"
          ellipsis
        >{{ stream.caption.text }}</Text>
      </Col>
    </NanaFrame>
    <Text
      v-else
      role="heading"
      :size="param.size"
      align="center"
      max-lines="2"
      ellipsis
    >{{ stream.caption.text }}</Text>
  </Col>
</template>

<style scoped>
.captions-root {
  width: fill;
  height: fill;
}
.captions-panel {
  width: fill;
  max-width: 1600px;
  padding: 10px 18px;
}
.full-w {
  width: fill;
}
</style>

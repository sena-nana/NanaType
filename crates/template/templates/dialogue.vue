<script setup>
defineMeta({
  name: { "zh-CN": "对话框", "zh-TW": "對話框", "en-US": "Dialogue", "ja-JP": "セリフ枠" },
  description: {
    "zh-CN": "经典台词展示框",
    "zh-TW": "經典台詞展示框",
    "en-US": "Standard dialogue box",
    "ja-JP": "標準のセリフ表示枠",
  },
  default_size: [796, 186],
  overscan: 0,
  supports_vertical: true,
});
</script>

<template>
  <DisplayTrack class="dialogue-root">
    <RichTextReveal class="dialogue-text" :bind="dialogue.document" follow-overflow />
  </DisplayTrack>
</template>

<style scoped>
.dialogue-root {
  width: fill;
  height: fill;
}
.dialogue-text {
  width: fill;
  height: fill;
}
</style>

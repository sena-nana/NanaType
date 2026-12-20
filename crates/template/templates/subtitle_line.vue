<script setup>
defineMeta({
  name: { "zh-CN": "单行字幕", "zh-TW": "單行字幕", "en-US": "Subtitle bar", "ja-JP": "1行字幕" },
  description: {
    "zh-CN": "任何皮肤都画成一行横向滑动的字幕条，隐藏姓名牌、头像和回复引用",
    "zh-TW": "任何皮膚都畫成一行橫向滑動的字幕條，隱藏名牌、頭像和回覆引用",
    "en-US": "Draws any skin as one sideways-sliding subtitle line, without name plate, portrait or reply quote",
    "ja-JP": "どのスキンも横にスライドする1行の字幕バーとして表示し、名札・アバター・返信引用を隠します",
  },
  default_size: [796, 120],
  overscan: 0,
  supports_vertical: true,
});
</script>

<template>
  <DisplayTrack class="subtitle-root" single-line>
    <RichTextReveal class="subtitle-text" :bind="dialogue.document" follow-overflow />
  </DisplayTrack>
</template>

<style scoped>
.subtitle-root {
  width: fill;
  height: fill;
}
.subtitle-text {
  width: fill;
  height: fill;
}
</style>

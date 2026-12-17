<script setup>
defineMeta({
  name: { "zh-CN": "弹幕", "zh-TW": "彈幕", "en-US": "Danmaku", "ja-JP": "コメント" },
  description: {
    "zh-CN": "观众弹幕记录",
    "zh-TW": "觀眾彈幕紀錄",
    "en-US": "Viewer danmaku log",
    "ja-JP": "視聴者コメントログ",
  },
  default_size: [420, 560],
  overscan: 0,
  supports_vertical: false,
});
</script>

<template>
  <LogFeed class="log-root" feed="danmaku" searchable />
</template>

<style scoped>
.log-root {
  width: fill;
  height: fill;
}
</style>

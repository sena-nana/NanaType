<script setup>
defineMeta({
  name: { "zh-CN": "弹幕", "en-US": "Danmaku" },
  description: { "zh-CN": "观众弹幕记录", "en-US": "Viewer danmaku log" },
  default_size: [420, 560],
  overscan: 0,
  supports_vertical: false,
});
</script>

<template>
  <NanaLog class="log-root" feed="danmaku" />
</template>

<style scoped>
.log-root {
  width: fill;
  height: fill;
}
</style>

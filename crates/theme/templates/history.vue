<script setup>
defineMeta({
  name: { "zh-CN": "历史记录", "en-US": "History" },
  description: { "zh-CN": "聊天历史记录", "en-US": "Chat history log" },
  default_size: [420, 560],
  overscan: 0,
  supports_vertical: false,
});
</script>

<template>
  <NanaLog class="log-root" feed="history" />
</template>

<style scoped>
.log-root {
  width: fill;
  height: fill;
}
</style>

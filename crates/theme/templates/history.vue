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
  <NanaPanel class="log-panel" :title="history.title">
    <NanaListItem
      v-for="item in history.items"
      :key="item.text"
      class="log-list"
      :title="item.speaker"
      :subtitle="item.text"
      density="compact"
    />
  </NanaPanel>
</template>

<style scoped>
.log-panel {
  width: fill;
  height: fill;
  padding: 12px 14px;
}
.log-list {
  width: fill;
  flex-grow: 1;
  overflow: hidden;
}
</style>

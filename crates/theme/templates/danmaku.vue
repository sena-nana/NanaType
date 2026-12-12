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
  <NanaPanel class="log-panel" title="DANMAKU">
    <NanaListItem
      v-for="msg in chat.messages"
      :key="msg.at_ms"
      class="log-list"
      :title="msg.user"
      :subtitle="msg.text"
      density="compact"
    >
      <template #leading>
        <NanaAvatar v-if="msg.has_avatar" :src="msg.avatar" :name="msg.user" size="28" />
      </template>
    </NanaListItem>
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

<script setup>
defineMeta({
  name: { "zh-CN": "历史记录", "zh-TW": "歷史紀錄", "en-US": "History", "ja-JP": "履歴" },
  description: {
    "zh-CN": "聊天历史记录",
    "zh-TW": "聊天歷史紀錄",
    "en-US": "Chat history log",
    "ja-JP": "発言履歴ログ",
  },
  default_size: [420, 560],
  overscan: 0,
  supports_vertical: false,
});
</script>

<template>
  <LogFeed class="log-root" feed="history" searchable />
</template>

<style scoped>
.log-root {
  width: fill;
  height: fill;
}
</style>

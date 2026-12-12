<script setup>
defineMeta({
  name: { "zh-CN": "对话框", "en-US": "Dialogue" },
  description: { "zh-CN": "经典台词展示框", "en-US": "Standard dialogue box" },
  default_size: [796, 186],
  overscan: 0,
  supports_vertical: true,
});
</script>

<template>
  <NanaDialogue class="dialogue-root" />
</template>

<style scoped>
.dialogue-root {
  width: fill;
  height: fill;
}
</style>

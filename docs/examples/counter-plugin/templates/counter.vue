<script setup>
defineMeta({
  name: { "zh-CN": "台词计数器", "en-US": "Line counter", "ja-JP": "セリフカウンター" },
  description: {
    "zh-CN": "统计播放台词，演示 Skin Kit 组件、画布和本地命令",
    "en-US": "Skin Kit components, canvas and local commands",
    "ja-JP": "Skin Kit コンポーネント、キャンバスとローカルコマンド",
  },
  default_size: [280, 140],
  overscan: 8,
});

const state = reactive({
  count: 0,
  label: "Lines played: 0",
});

function redraw() {
  drawCanvas("meter", 240, 24, (ctx) => {
    ctx.roundRect(0, 0, 240, 24, 8, [225, 230, 235, 255]);
    ctx.roundRect(0, 0, Math.min(state.count, 20) * 12, 24, 8, [60, 150, 210, 255]);
  });
}

onEvent("line_start", () => {
  state.count += 1;
  state.label = "Lines played: " + state.count;
  redraw();
});

defineCommand("reset", () => {
  state.count = 0;
  state.label = "Lines played: 0";
  redraw();
}, "Reset counter");

redraw();
</script>

<template>
  <NanaPanel id="counter" class="counter-panel">
    <Col gap="8" align="start">
      <Text id="label" role="body">{{ state.label }}</Text>
      <NanaCanvas id="meter" width="240" height="24" />
      <NanaBadge id="reset-button" variant="accent" @click="reset">Reset</NanaBadge>
    </Col>
  </NanaPanel>
</template>

<style scoped>
.counter-panel {
  width: fill;
  height: fill;
  padding: 12px;
}
</style>

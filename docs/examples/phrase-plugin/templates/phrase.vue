<script setup>
defineMeta({
  name: { "zh-CN": "随行短句", "en-US": "Phrase card", "ja-JP": "ひとことカード" },
  description: {
    "zh-CN": "每播放一句台词换一条短句，演示声明式数据与按值查询",
    "en-US": "Declared data read by value, one phrase per line",
    "ja-JP": "宣言済みデータを値として読み、台詞ごとに一言を表示",
  },
  default_size: [320, 96],
  overscan: 8,
});

const state = reactive({
  index: 0,
  phrase: "…",
});

function nextPhrase() {
  const slice = useData("phrases", {
    kind: "slice",
    pointer: "/phrases",
    start: state.index,
    count: 1,
  });
  if (Array.isArray(slice) && slice.length > 0) {
    state.phrase = String(slice[0]);
    state.index += 1;
  } else if (state.index > 0) {
    state.index = 0;
    const first = useData("phrases", {
      kind: "slice",
      pointer: "/phrases",
      start: 0,
      count: 1,
    });
    if (Array.isArray(first) && first.length > 0) {
      state.phrase = String(first[0]);
      state.index = 1;
    }
  }
}

onEvent("init", () => {
  nextPhrase();
});

onEvent("line_start", () => {
  nextPhrase();
});
</script>

<template>
  <NanaCard id="phrase-card" class="phrase-card">
    <Text id="phrase" role="body">{{ state.phrase }}</Text>
  </NanaCard>
</template>

<style scoped>
.phrase-card {
  width: fill;
  height: fill;
  padding: 12px 16px;
}
</style>

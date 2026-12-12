<script setup>
let tick = 0;
const state = reactive({
  rows: [],
});

function redraw() {
  drawCanvas("c", 320, 180, (ctx) => {
    for (let i = 1; i <= 2047; i++) {
      const x = (i * 7 + tick) % 300;
      ctx.roundRect(x, (i * 3) % 160, 6, 6, 2, [i % 255, 80, 200, 255]);
    }
  });
  const rows = [];
  for (let i = 1; i <= 60; i++) {
    rows.push({ text: "row " + i + " · " + tick });
  }
  state.rows = rows;
}

onEvent("tick", () => {
  tick += 1;
  redraw();
});

onEvent("line_start", () => {
  tick += 1;
  redraw();
});

redraw();
</script>

<template>
  <NanaPanel id="root">
    <Col id="wrap">
      <NanaCanvas id="c" width="320" height="180" />
      <Col id="rows">
        <Text v-for="item in state.rows" role="body">{{ item.text }}</Text>
      </Col>
    </Col>
  </NanaPanel>
</template>

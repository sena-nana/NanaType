<script setup>
defineMeta({
  name: { "zh-CN": "待办清单（朱砂华灯）", "zh-TW": "待辦清單（朱砂華燈）", "en-US": "To-do list (Lantern)", "ja-JP": "やることリスト（ランタン）" },
  description: {
    "zh-CN": "显示本场直播的目标清单与完成进度",
    "zh-TW": "顯示本場直播的目標清單與完成進度",
    "en-US": "The stream's goals and how many are done",
    "ja-JP": "配信の目標リストと達成状況を表示",
  },
  overrides: "nanatype.todo",
  default_size: [340, 360],
  overscan: 10,
});

defineParams({
  title: {
    type: "text",
    default: "今日目标",
    name: { "zh-CN": "标题", "zh-TW": "標題", "en-US": "Title", "ja-JP": "タイトル" },
  },
  show_progress: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示进度", "zh-TW": "顯示進度", "en-US": "Show progress", "ja-JP": "進捗を表示" },
  },
  hide_done: {
    type: "bool",
    default: false,
    name: { "zh-CN": "隐藏已完成", "zh-TW": "隱藏已完成", "en-US": "Hide finished items", "ja-JP": "完了済みを隠す" },
  },
});
</script>

<template>
  <Col v-if="stream.has_todos" class="fill" gap="5">
    <NanaCard variant="bare" class="piece full-w">
      <NanaCard variant="slip" class="back" />
      <Col class="full-w todo-head" gap="4">
        <Row class="full-w" gap="10" align="center">
          <Text class="grow" role="heading" max-lines="1" ellipsis>{{ param.title }}</Text>
          <Text v-if="param.show_progress" role="heading" color="text">{{ stream.todo_done | int }}/{{ stream.todo_count | int }}</Text>
        </Row>
        <NanaProgress v-if="param.show_progress" class="full-w" variant="inlay" :value="stream.todo_progress" thickness="4" />
      </Col>
    </NanaCard>
    <template
      v-for="todo in stream.todos"
      :key="todo.text"
      class="todo-list"
      gap="5"
      max-items="12"
    >
      <Col class="full-w">
        <NanaCard v-if="!todo.done" variant="bare" class="piece full-w">
          <NanaCard variant="slip" class="back" />
          <Col class="full-w todo-slip" gap="4">
            <Row class="full-w" gap="10" align="center">
              <Text class="todo-mark" role="body" size="15" color="text" align="center">○</Text>
              <Text class="grow" role="body" size="15" max-lines="2" ellipsis>{{ todo.text }}</Text>
            </Row>
          </Col>
        </NanaCard>
        <NanaCard v-if="todo.done && !param.hide_done" variant="bare" class="piece full-w">
          <NanaCard variant="slip" class="back" />
          <Col class="full-w todo-slip" gap="4">
            <Row class="full-w" gap="10" align="center">
              <Text class="todo-mark" role="body" size="15" align="center">✓</Text>
              <Text class="grow todo-done" role="body" size="15" color="text" max-lines="2" ellipsis>{{ todo.text }}</Text>
            </Row>
          </Col>
        </NanaCard>
      </Col>
    </template>
  </Col>
</template>

<style scoped>
.piece {
  padding: 0px;
}
.back {
  position: absolute;
  inset: 0px;
}
.fill {
  width: fill;
  height: fill;
}
.full-w {
  width: fill;
}
.grow {
  flex-grow: 1;
  flex-shrink: 1;
}
.todo-head {
  padding: 8px 54px 12px 54px;
}
.todo-list {
  width: fill;
  flex-grow: 1;
  overflow: hidden;
}
.todo-slip {
  padding: 6px 54px 8px 54px;
}
.todo-done {
  opacity: 0.8;
}
.todo-mark {
  min-width: 18px;
}
</style>

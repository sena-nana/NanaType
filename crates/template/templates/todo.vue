<script setup>
defineMeta({
  name: { "zh-CN": "待办清单", "zh-TW": "待辦清單", "en-US": "To-do list", "ja-JP": "やることリスト" },
  description: {
    "zh-CN": "显示本场直播的目标清单与完成进度",
    "zh-TW": "顯示本場直播的目標清單與完成進度",
    "en-US": "The stream's goals and how many are done",
    "ja-JP": "配信の目標リストと達成状況を表示",
  },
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
  <NanaPanel v-if="stream.has_todos" class="todo-panel">
    <Col class="todo-stack" gap="10">
      <NanaHeader class="full-w" density="compact" :title="param.title">
        <template #trailing>
          <Text v-if="param.show_progress" role="heading" color="accent">{{ stream.todo_done | int }}/{{ stream.todo_count | int }}</Text>
        </template>
      </NanaHeader>
      <NanaProgress v-if="param.show_progress" class="full-w" :value="stream.todo_progress" thickness="6" />
      <template
        v-for="todo in stream.todos"
        :key="todo.text"
        class="todo-list"
        gap="6"
        max-items="12"
      >
        <Col class="full-w">
          <Row v-if="!todo.done" class="full-w" gap="10" align="center">
            <Text class="todo-mark" role="body" color="text_muted" align="center">○</Text>
            <Text class="todo-text" role="body" size="15" max-lines="2" ellipsis>{{ todo.text }}</Text>
          </Row>
          <Row v-if="todo.done && !param.hide_done" class="full-w" gap="10" align="center">
            <Text class="todo-mark" role="body" color="accent" align="center">✓</Text>
            <Text class="todo-text" role="body" size="15" color="text_muted" max-lines="2" ellipsis>{{ todo.text }}</Text>
          </Row>
        </Col>
      </template>
    </Col>
  </NanaPanel>
</template>

<style scoped>
.todo-panel {
  width: fill;
  height: fill;
  padding: 12px 14px;
}
.todo-stack {
  width: fill;
  height: fill;
}
.todo-list {
  width: fill;
  flex-grow: 1;
  overflow: hidden;
}
.todo-mark {
  min-width: 22px;
}
.todo-text {
  flex-grow: 1;
  flex-shrink: 1;
}
.full-w {
  width: fill;
}
</style>

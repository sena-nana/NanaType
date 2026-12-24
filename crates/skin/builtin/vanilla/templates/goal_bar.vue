<script setup>
defineMeta({
  name: { "zh-CN": "目标进度条（香草）", "zh-TW": "目標進度條（香草）", "en-US": "Goal bar (Vanilla)", "ja-JP": "目標バー（バニラ）" },
  description: {
    "zh-CN": "显示本场营收、上舰数或弹幕数距离目标还有多远",
    "zh-TW": "顯示本場營收、上艦數或彈幕數距離目標還有多遠",
    "en-US": "Shows how close this stream's revenue, memberships or chat count is to a goal",
    "ja-JP": "今回の配信の収益・メンバー数・コメント数の目標達成度を表示します",
  },
  overrides: "nanatype.goal_bar",
  default_size: [460, 84],
  overscan: 10,
  fit: "scale",
});

defineParams({
  title: {
    type: "text",
    default: "GOAL",
    name: { "zh-CN": "目标名称", "zh-TW": "目標名稱", "en-US": "Goal name", "ja-JP": "目標名" },
  },
  metric: {
    type: "enum",
    default: "revenue",
    name: { "zh-CN": "统计内容", "zh-TW": "統計內容", "en-US": "Counts", "ja-JP": "集計対象" },
    options: [
      { id: "revenue", name: { "zh-CN": "营收（醒目留言 + 礼物 + 上舰，元）", "zh-TW": "營收（醒目留言 + 禮物 + 上艦，元）", "en-US": "Revenue (Super Chats + gifts + memberships, ¥)", "ja-JP": "収益（スパチャ + ギフト + メンバー、元）" } },
      { id: "superchat", name: { "zh-CN": "醒目留言金额（元）", "zh-TW": "醒目留言金額（元）", "en-US": "Super Chat revenue (¥)", "ja-JP": "スーパーチャット金額（元）" } },
      { id: "members", name: { "zh-CN": "上舰人数", "zh-TW": "上艦人數", "en-US": "Memberships", "ja-JP": "メンバー加入数" } },
      { id: "messages", name: { "zh-CN": "弹幕条数", "zh-TW": "彈幕條數", "en-US": "Chat messages", "ja-JP": "コメント数" } },
    ],
  },
  goal: {
    type: "number",
    default: 1000,
    min: 1,
    max: 10000000,
    step: 1,
    name: { "zh-CN": "目标值", "zh-TW": "目標值", "en-US": "Goal", "ja-JP": "目標値" },
  },
  show_numbers: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示当前值 / 目标值", "zh-TW": "顯示目前值 / 目標值", "en-US": "Show current / goal", "ja-JP": "現在値 / 目標値を表示" },
  },
});
</script>

<template>
  <NanaFrame class="goal-card">
    <Col class="foot" align="start" justify="end">
      <NanaProgress
        v-if="param.metric == 'revenue'"
        class="bar"
        :value="chat.revenue_total"
        :max-bind="param.goal"
        thickness="4"
      />
      <NanaProgress
        v-if="param.metric == 'superchat'"
        class="bar"
        :value="chat.superchat_total"
        :max-bind="param.goal"
        thickness="4"
      />
      <NanaProgress
        v-if="param.metric == 'members'"
        class="bar"
        :value="chat.member_count"
        :max-bind="param.goal"
        thickness="4"
      />
      <NanaProgress
        v-if="param.metric == 'messages'"
        class="bar"
        :value="chat.message_count"
        :max-bind="param.goal"
        thickness="4"
      />
    </Col>
    <Col class="goal-stack" gap="10" justify="center">
      <Row class="full-w" gap="10" align="center" justify="space_between">
        <Text class="goal-title" role="heading" max-lines="1" ellipsis>{{ param.title }}</Text>
        <Text
          v-if="param.show_numbers && param.metric == 'revenue'"
          role="heading"
          color="text_muted"
        >¥{{ chat.revenue_total | int }} / ¥{{ param.goal | int }}</Text>
        <Text
          v-if="param.show_numbers && param.metric == 'superchat'"
          role="heading"
          color="text_muted"
        >¥{{ chat.superchat_total | int }} / ¥{{ param.goal | int }}</Text>
        <Text
          v-if="param.show_numbers && param.metric == 'members'"
          role="heading"
          color="text_muted"
        >{{ chat.member_count }} / {{ param.goal | int }}</Text>
        <Text
          v-if="param.show_numbers && param.metric == 'messages'"
          role="heading"
          color="text_muted"
        >{{ chat.message_count }} / {{ param.goal | int }}</Text>
      </Row>
    </Col>
  </NanaFrame>
</template>

<style scoped>
.goal-card {
  width: fill;
  height: fill;
  padding: 12px 26px;
}
.goal-stack {
  width: fill;
  height: fill;
}
.goal-title {
  flex-grow: 1;
  flex-shrink: 1;
}
.full-w {
  width: fill;
}
.foot {
  position: absolute;
  inset: -12px -26px;
}
.bar {
  width: fill;
}
</style>

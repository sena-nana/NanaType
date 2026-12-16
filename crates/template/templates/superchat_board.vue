<script setup>
defineMeta({
  name: { "zh-CN": "醒目留言板", "zh-TW": "醒目留言板", "en-US": "Super Chat board", "ja-JP": "スーパーチャットボード" },
  description: {
    "zh-CN": "置顶显示直播间的醒目留言，按金额配色，到期自动消失",
    "zh-TW": "置頂顯示直播間的醒目留言，依金額配色，到期自動消失",
    "en-US": "Pins the room's Super Chats, coloured by tier, until they expire",
    "ja-JP": "スーパーチャットを金額の色で固定表示し、期限で消えます",
  },
  default_size: [380, 480],
  overscan: 10,
});

defineParams({
  title: {
    type: "text",
    default: "SUPER CHAT",
    name: { "zh-CN": "标题", "zh-TW": "標題", "en-US": "Title", "ja-JP": "タイトル" },
  },
  show_header: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示标题与总额", "zh-TW": "顯示標題與總額", "en-US": "Show title and total", "ja-JP": "タイトルと合計を表示" },
  },
  show_avatar: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示头像", "zh-TW": "顯示頭像", "en-US": "Show avatars", "ja-JP": "アイコンを表示" },
  },
  show_timer: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示剩余时间条", "zh-TW": "顯示剩餘時間條", "en-US": "Show time-left bar", "ja-JP": "残り時間バーを表示" },
  },
  hide_when_empty: {
    type: "bool",
    default: true,
    name: { "zh-CN": "没有留言时隐藏", "zh-TW": "沒有留言時隱藏", "en-US": "Hide when empty", "ja-JP": "空のときは隠す" },
  },
});

definePresets({
  board: {
    name: { "zh-CN": "完整面板", "zh-TW": "完整面板", "en-US": "Full board", "ja-JP": "フルボード" },
    order: 1,
    values: { show_header: true, show_avatar: true, show_timer: true, hide_when_empty: true },
  },
  minimal: {
    name: { "zh-CN": "极简列表", "zh-TW": "極簡列表", "en-US": "Minimal list", "ja-JP": "ミニマル" },
    order: 2,
    values: { show_header: false, show_avatar: false, show_timer: false, hide_when_empty: true },
  },
});
</script>

<template>
  <NanaPanel v-if="chat.has_superchats || !param.hide_when_empty" class="sc-board">
    <Col class="sc-stack" gap="10">
      <NanaHeader v-if="param.show_header" class="full-w" density="compact" :title="param.title">
        <template #trailing>
          <Text v-if="chat.superchat_total" role="heading" color="text_muted">¥{{ chat.superchat_total | int }}</Text>
        </template>
      </NanaHeader>
      <template
        v-for="sc in chat.superchats"
        :key="sc.at_ms"
        class="sc-list"
        gap="8"
        max-items="8"
      >
        <NanaCard class="sc-card" density="compact">
          <Col class="full-w" gap="6">
            <Row class="full-w" gap="8" align="center">
              <NanaAvatar
                v-if="param.show_avatar && sc.has_avatar"
                :src="sc.avatar"
                :name="sc.user"
                size="30"
              />
              <Text class="flex-1" role="heading" max-lines="1" ellipsis>{{ sc.user }}</Text>
              <Text v-if="sc.tier == 1" class="sc-t1" role="heading">{{ sc.amount }}</Text>
              <Text v-else-if="sc.tier == 2" class="sc-t2" role="heading">{{ sc.amount }}</Text>
              <Text v-else-if="sc.tier == 3" class="sc-t3" role="heading">{{ sc.amount }}</Text>
              <Text v-else-if="sc.tier == 4" class="sc-t4" role="heading">{{ sc.amount }}</Text>
              <Text v-else-if="sc.tier == 5" class="sc-t5" role="heading">{{ sc.amount }}</Text>
              <Text v-else-if="sc.tier == 6" class="sc-t6" role="heading">{{ sc.amount }}</Text>
            </Row>
            <Text v-if="sc.has_text" class="full-w" role="body" size="15" max-lines="4" ellipsis>{{ sc.text }}</Text>
            <NanaProgress v-if="param.show_timer" class="full-w" :value="sc.remaining" thickness="3" />
          </Col>
        </NanaCard>
      </template>
    </Col>
  </NanaPanel>
</template>

<style scoped>
.sc-board {
  width: fill;
  height: fill;
  padding: 12px 14px;
}
.sc-stack {
  width: fill;
  height: fill;
}
.sc-list {
  width: fill;
  flex-grow: 1;
  overflow: hidden;
}
.sc-card {
  width: fill;
  padding: 9px 12px;
}
.full-w {
  width: fill;
}
.flex-1 {
  flex-grow: 1;
}
.sc-t1 { color: var(--sc-tier-1); }
.sc-t2 { color: var(--sc-tier-2); }
.sc-t3 { color: var(--sc-tier-3); }
.sc-t4 { color: var(--sc-tier-4); }
.sc-t5 { color: var(--sc-tier-5); }
.sc-t6 { color: var(--sc-tier-6); }
</style>

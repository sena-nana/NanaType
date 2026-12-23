<script setup>
defineMeta({
  name: { "zh-CN": "醒目留言板（红包）", "zh-TW": "醒目留言板（紅包）", "en-US": "Super Chat board (red envelopes)", "ja-JP": "スーパーチャットボード（紅包）" },
  description: {
    "zh-CN": "置顶显示直播间的醒目留言，按金额配色，到期自动消失",
    "zh-TW": "置頂顯示直播間的醒目留言，依金額配色，到期自動消失",
    "en-US": "Pins the room's Super Chats, coloured by tier, until they expire",
    "ja-JP": "スーパーチャットを金額の色で固定表示し、期限で消えます",
  },
  overrides: "nanatype.superchat_board",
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
  <Col v-if="chat.has_superchats || !param.hide_when_empty" class="fill" gap="10">
    <NanaCard v-if="param.show_header" variant="bare" class="piece full-w">
      <NanaCard variant="lintel" class="back" />
      <Col class="full-w sc-head" gap="4">
        <Row class="full-w" gap="10" align="center">
          <Text class="grow" role="heading" max-lines="1" ellipsis>{{ param.title }}</Text>
          <Text v-if="chat.superchat_total" role="heading" color="text_muted">¥{{ chat.superchat_total | int }}</Text>
        </Row>
      </Col>
    </NanaCard>
    <template
      v-for="sc in chat.superchats"
      :key="sc.at_ms"
      class="sc-list"
      gap="10"
      max-items="8"
    >
      <NanaCard variant="bare" class="piece full-w">
        <NanaCard variant="envelope" class="back" />
        <Col class="full-w sc-card" gap="4">
          <Row class="full-w" gap="8" align="center">
            <NanaAvatar
              v-if="param.show_avatar && sc.has_avatar"
              :src="sc.avatar"
              :name="sc.user"
              size="30"
            />
            <Text class="grow" role="heading" max-lines="1" ellipsis>{{ sc.user }}</Text>
            <NanaBadge variant="coin" :text="sc.amount" />
          </Row>
          <Text v-if="sc.has_text" class="full-w" role="body" size="15" max-lines="4" ellipsis>{{ sc.text }}</Text>
          <NanaProgress v-if="param.show_timer" class="full-w" variant="inlay" :value="sc.remaining" thickness="3" />
        </Col>
      </NanaCard>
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
.sc-head {
  padding: 14px 24px 9px 24px;
}
.sc-list {
  width: fill;
  flex-grow: 1;
  overflow: hidden;
}
.sc-card {
  padding: 12px 18px 16px 18px;
}
</style>

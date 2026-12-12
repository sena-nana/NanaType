<script setup>
defineMeta({
  name: { "zh-CN": "最近支持", "zh-TW": "最近支持", "en-US": "Recent supporters", "ja-JP": "最近のサポーター" },
  description: {
    "zh-CN": "列出最近的醒目留言、礼物和上舰，附本场合计",
    "zh-TW": "列出最近的醒目留言、禮物和上艦，附本場合計",
    "en-US": "Lists the latest Super Chats, gifts and memberships with the session total",
    "ja-JP": "最近のスパチャ・ギフト・メンバー加入と配信の合計を表示",
  },
  default_size: [340, 320],
  overscan: 10,
});

defineParams({
  title: {
    type: "text",
    default: "感谢支持",
    name: { "zh-CN": "标题", "zh-TW": "標題", "en-US": "Title", "ja-JP": "タイトル" },
  },
  show_total: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示本场合计", "zh-TW": "顯示本場合計", "en-US": "Show session total", "ja-JP": "配信の合計を表示" },
  },
  show_avatar: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示头像", "zh-TW": "顯示頭像", "en-US": "Show avatars", "ja-JP": "アイコンを表示" },
  },
});
</script>

<template>
  <NanaPanel v-if="chat.has_supporters" class="sup-panel">
    <Col class="sup-stack" gap="8">
      <NanaHeader class="full-w" density="compact" :title="param.title">
        <template #trailing>
          <Text v-if="param.show_total && chat.revenue_total" role="heading" color="accent">¥{{ chat.revenue_total | int }}</Text>
        </template>
      </NanaHeader>
      <template
        v-for="sup in chat.supporters"
        :key="sup.at_ms"
        class="sup-list"
        gap="6"
        max-items="6"
      >
        <Row class="full-w" gap="10" align="center">
          <NanaAvatar
            v-if="param.show_avatar && sup.has_avatar"
            :src="sup.avatar"
            :name="sup.user"
            size="28"
          />
          <Text class="sup-user" role="body" size="15" max-lines="1" ellipsis>{{ sup.user }}</Text>
          <Text role="meta" color="accent" max-lines="1">{{ sup.amount }}</Text>
        </Row>
      </template>
    </Col>
  </NanaPanel>
</template>

<style scoped>
.sup-panel {
  width: fill;
  height: fill;
  padding: 12px 14px;
}
.sup-stack {
  width: fill;
  height: fill;
}
.sup-list {
  width: fill;
  flex-grow: 1;
  overflow: hidden;
}
.sup-user {
  flex-grow: 1;
  flex-shrink: 1;
}
.full-w {
  width: fill;
}
</style>

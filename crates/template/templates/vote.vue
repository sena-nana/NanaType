<script setup>
defineMeta({
  name: { "zh-CN": "弹幕投票", "zh-TW": "彈幕投票", "en-US": "Chat vote", "ja-JP": "コメント投票" },
  description: {
    "zh-CN": "观众发送序号投票，实时显示各选项票数与占比",
    "zh-TW": "觀眾傳送序號投票，即時顯示各選項票數與占比",
    "en-US": "Viewers vote by number; shows each option's count and share live",
    "ja-JP": "視聴者が番号で投票し、各選択肢の票数と割合をリアルタイム表示",
  },
  default_size: [420, 300],
  overscan: 10,
});

defineParams({
  hint: {
    type: "text",
    default: "发送序号参与投票",
    name: { "zh-CN": "投票提示", "zh-TW": "投票提示", "en-US": "How to vote", "ja-JP": "投票の案内" },
  },
  votes_suffix: {
    type: "text",
    default: "票",
    allow_empty: true,
    name: { "zh-CN": "票数单位", "zh-TW": "票數單位", "en-US": "Votes unit", "ja-JP": "票の単位" },
  },
  winner_label: {
    type: "text",
    default: "★ 胜出",
    name: { "zh-CN": "胜出标记", "zh-TW": "勝出標記", "en-US": "Winner label", "ja-JP": "勝者ラベル" },
  },
  show_counts: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示票数", "zh-TW": "顯示票數", "en-US": "Show counts", "ja-JP": "票数を表示" },
  },
});
</script>

<template>
  <NanaFrame v-if="chat.vote.active" class="vote-card">
    <Col class="vote-stack" gap="10">
      <Row class="full-w" gap="10" align="center">
        <Text class="flex-shrink-1" role="heading" max-lines="2" ellipsis>{{ chat.vote.title }}</Text>
        <NanaBadge v-if="chat.vote.has_timer">{{ chat.vote.remaining_ms | mm:ss }}</NanaBadge>
        <Text role="meta" color="text_muted">{{ chat.vote.total }}{{ param.votes_suffix }}</Text>
      </Row>
      <template
        v-for="opt in chat.vote.options"
        :key="opt.index"
        class="vote-options"
        gap="8"
        max-items="9"
      >
        <Col class="full-w" gap="4">
          <Row class="full-w" gap="8" align="center">
            <Text class="flex-shrink-1" role="body" size="15" max-lines="1" ellipsis>{{ opt.index }}. {{ opt.label }}</Text>
            <Text v-if="chat.vote.closed && opt.leading" role="meta" color="accent">{{ param.winner_label }}</Text>
            <Text v-if="param.show_counts" role="meta" color="text_muted">{{ opt.count }} · {{ opt.share | percent }}</Text>
          </Row>
          <NanaProgress class="full-w" :value="opt.share" thickness="8" />
        </Col>
      </template>
      <Text v-if="chat.vote.open" role="caption" color="text_muted" max-lines="1">{{ param.hint }}</Text>
    </Col>
  </NanaFrame>
</template>

<style scoped>
.vote-card {
  width: fill;
  height: fill;
  padding: 14px 16px;
}
.vote-stack {
  width: fill;
  height: fill;
}
.vote-options {
  width: fill;
  flex-grow: 1;
  overflow: hidden;
}
.full-w {
  width: fill;
}
.flex-shrink-1 {
  flex-grow: 1;
  flex-shrink: 1;
}
</style>

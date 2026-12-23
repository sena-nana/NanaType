<script setup>
defineMeta({
  name: { "zh-CN": "弹幕投票（木牌）", "zh-TW": "彈幕投票（木牌）", "en-US": "Chat vote (plaques)", "ja-JP": "コメント投票（木札）" },
  description: {
    "zh-CN": "观众发送序号投票，实时显示各选项票数与占比",
    "zh-TW": "觀眾傳送序號投票，即時顯示各選項票數與占比",
    "en-US": "Viewers vote by number; shows each option's count and share live",
    "ja-JP": "視聴者が番号で投票し、各選択肢の票数と割合をリアルタイム表示",
  },
  overrides: "nanatype.vote",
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
  <Col v-if="chat.vote.active" class="vote-stack" gap="16">
    <NanaCard variant="bare" class="piece full-w">
      <NanaCard variant="lintel" class="back" />
      <Col class="full-w vote-head" gap="4">
        <Row class="full-w" gap="10" align="center">
          <Text class="grow" role="heading" max-lines="2" ellipsis>{{ chat.vote.title }}</Text>
          <NanaBadge v-if="chat.vote.has_timer">{{ chat.vote.remaining_ms | mm:ss }}</NanaBadge>
          <Text role="meta" color="text_muted">{{ chat.vote.total }}{{ param.votes_suffix }}</Text>
        </Row>
      </Col>
    </NanaCard>
    <template
      v-for="opt in chat.vote.options"
      :key="opt.index"
      class="vote-options"
      gap="14"
      max-items="9"
    >
      <NanaCard variant="bare" class="piece full-w">
        <NanaCard variant="plaque" class="back" />
        <Col class="full-w vote-plaque" gap="4">
          <Row class="full-w" gap="8" align="center">
            <Text class="grow" role="body" size="15" max-lines="1" ellipsis>{{ opt.index }}. {{ opt.label }}</Text>
            <Text v-if="chat.vote.closed && opt.leading" role="meta" color="text">{{ param.winner_label }}</Text>
            <Text v-if="param.show_counts" role="meta" color="text">{{ opt.count }} · {{ opt.share | percent }}</Text>
          </Row>
          <NanaProgress class="full-w" variant="inlay" :value="opt.share" thickness="4" />
        </Col>
      </NanaCard>
    </template>
    <Row v-if="chat.vote.open" class="full-w" justify="center">
      <NanaCard variant="bare" class="piece">
        <NanaCard variant="lintel" class="back" />
        <Col class="full-w vote-hint" gap="4">
          <Text role="caption" color="text_muted" max-lines="1">{{ param.hint }}</Text>
        </Col>
      </NanaCard>
    </Row>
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
.vote-stack {
  width: fill;
  height: fill;
}
.vote-head {
  padding: 14px 24px 9px 24px;
}
.vote-options {
  width: fill;
  flex-grow: 1;
  overflow: visible;
}
.vote-plaque {
  padding: 10px 28px 13px 28px;
}
.vote-hint {
  padding: 13px 26px 8px 26px;
}
</style>

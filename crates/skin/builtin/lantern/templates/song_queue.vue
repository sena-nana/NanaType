<script setup>
defineMeta({
  name: { "zh-CN": "点歌队列（经折）", "zh-TW": "點歌佇列（經摺）", "en-US": "Song requests (concertina book)", "ja-JP": "リクエスト曲（折本）" },
  description: {
    "zh-CN": "显示正在播放的点歌和排队中的歌曲",
    "zh-TW": "顯示正在播放的點歌和排隊中的歌曲",
    "en-US": "Shows the request playing and the songs waiting",
    "ja-JP": "再生中のリクエストと待ちの曲を表示",
  },
  overrides: "nanatype.song_queue",
  default_size: [380, 420],
  overscan: 10,
});

defineParams({
  title: {
    type: "text",
    default: "点歌列表",
    name: { "zh-CN": "标题", "zh-TW": "標題", "en-US": "Title", "ja-JP": "タイトル" },
  },
  now_label: {
    type: "text",
    default: "正在播放",
    name: { "zh-CN": "正在播放标签", "zh-TW": "正在播放標籤", "en-US": "Now playing label", "ja-JP": "再生中ラベル" },
  },
  empty_text: {
    type: "text",
    default: "发送「点歌 歌名」来点歌",
    allow_empty: true,
    name: { "zh-CN": "空队列提示", "zh-TW": "空佇列提示", "en-US": "Empty queue text", "ja-JP": "空のときの案内" },
  },
  show_user: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示点歌人", "zh-TW": "顯示點歌人", "en-US": "Show who asked", "ja-JP": "リクエストした人を表示" },
  },
  hide_when_empty: {
    type: "bool",
    default: false,
    name: { "zh-CN": "没有点歌时隐藏", "zh-TW": "沒有點歌時隱藏", "en-US": "Hide when empty", "ja-JP": "空のときは隠す" },
  },
});
</script>

<template>
  <Col v-if="chat.has_songs || chat.has_now_song || !param.hide_when_empty" class="fill">
    <NanaCard variant="book" class="back" />
    <Col class="songs-stack" gap="10">
      <NanaHeader class="full-w" density="compact" :title="param.title">
        <template #trailing>
          <Text v-if="chat.has_songs" role="heading" color="text_muted">{{ chat.song_count }}</Text>
        </template>
      </NanaHeader>
      <NanaCard v-if="chat.has_now_song" variant="label" class="songs-now" density="compact">
        <Text role="meta" color="text_muted">{{ param.now_label }}</Text>
        <Text role="heading" max-lines="1" ellipsis>{{ chat.now_song.song }}</Text>
        <Text v-if="param.show_user" role="caption" color="text_muted" max-lines="1" ellipsis>{{ chat.now_song.user }}</Text>
      </NanaCard>
      <NanaDivider v-if="chat.has_now_song && chat.has_songs" />
      <template
        v-for="req in chat.songs"
        :key="req.index"
        class="songs-list"
        gap="6"
        max-items="12"
      >
        <Row class="songs-row" gap="10" align="center">
          <Text class="songs-idx" role="meta" color="text_muted">{{ req.index }}</Text>
          <Text class="songs-song" role="body" size="15" max-lines="1" ellipsis>{{ req.song }}</Text>
          <Text
            v-if="param.show_user"
            class="songs-user"
            role="caption"
            color="text_muted"
            max-lines="1"
            ellipsis
          >{{ req.user }}</Text>
        </Row>
      </template>
      <Text
        v-if="!chat.has_songs && !chat.has_now_song"
        role="caption"
        color="text_muted"
      >{{ param.empty_text }}</Text>
    </Col>
  </Col>
</template>

<style scoped>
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
.songs-stack {
  width: fill;
  height: fill;
  padding: 30px 26px 30px 26px;
}
.songs-now {
  width: fill;
  padding: 9px 12px;
}
.songs-list {
  width: fill;
  flex-grow: 1;
  overflow: hidden;
}
.songs-row {
  width: fill;
  padding: 2px 4px;
}
.songs-idx {
  min-width: 20px;
}
.songs-song {
  flex-grow: 1;
  flex-shrink: 1;
}
.songs-user {
  max-width: 120px;
}
</style>

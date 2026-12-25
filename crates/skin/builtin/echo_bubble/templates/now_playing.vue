<script setup>
defineMeta({
  name: { "zh-CN": "正在播放（Echo 气泡）", "zh-TW": "現正播放（Echo 氣泡）", "en-US": "Now Playing (Echo Bubble)", "ja-JP": "再生中（Echo バブル）" },
  description: {
    "zh-CN": "展示专辑封面、曲目信息、进度条与当前歌词",
    "zh-TW": "顯示專輯封面、曲目資訊、進度條與目前歌詞",
    "en-US": "Album cover, track metadata, progress bar, and live lyric line",
    "ja-JP": "アルバムアート・曲情報・進行バー・現在の歌詞を表示",
  },
  overrides: "nanatype.now_playing",
  default_size: [460, 128],
  overscan: 10,
  fit: "scale",
  supports_vertical: false,
});

defineParams({
  show_cover: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示专辑封面", "zh-TW": "顯示專輯封面", "en-US": "Show album art", "ja-JP": "ジャケット画像を表示" },
  },
  show_lyrics: {
    type: "bool",
    default: true,
    name: { "zh-CN": "内嵌当前歌词", "zh-TW": "內嵌目前歌詞", "en-US": "Show current lyric", "ja-JP": "現在の歌詞を表示" },
  },
  show_progress: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示播放进度条", "zh-TW": "顯示播放進度條", "en-US": "Show progress bar", "ja-JP": "進行バーを表示" },
  },
  cover_shape: {
    type: "enum",
    default: "rounded",
    name: { "zh-CN": "封面形状", "zh-TW": "封面形狀", "en-US": "Cover shape", "ja-JP": "ジャケット形状" },
    options: [
      { id: "rounded", name: { "zh-CN": "圆角方形", "zh-TW": "圓角方形", "en-US": "Rounded", "ja-JP": "角丸" } },
      { id: "circle", name: { "zh-CN": "圆形黑胶", "zh-TW": "圓形黑膠", "en-US": "Vinyl circle", "ja-JP": "レコード風円形" } },
    ],
  },
  compact: {
    type: "bool",
    default: false,
    name: { "zh-CN": "紧凑布局", "zh-TW": "緊湊版面", "en-US": "Compact layout", "ja-JP": "コンパクト表示" },
  },
});

definePresets({
  card: {
    name: { "zh-CN": "标准卡片", "zh-TW": "標準卡片", "en-US": "Card", "ja-JP": "標準カード" },
    order: 1,
    values: { show_cover: true, show_lyrics: true, show_progress: true, cover_shape: "rounded", compact: false },
  },
  compact: {
    name: { "zh-CN": "紧凑迷你", "zh-TW": "緊湊迷你", "en-US": "Compact", "ja-JP": "コンパクト" },
    order: 2,
    values: { show_cover: true, show_lyrics: false, show_progress: false, compact: true },
  },
  vinyl: {
    name: { "zh-CN": "黑胶唱片", "zh-TW": "黑膠唱片", "en-US": "Vinyl", "ja-JP": "レコード" },
    order: 3,
    values: { show_cover: true, show_lyrics: true, show_progress: true, cover_shape: "circle", compact: false },
  },
});
</script>

<template>
  <NanaFrame v-if="media.has_track" class="card">
    <NanaCard v-if="param.show_cover && media.has_cover" variant="bubble" class="back" />
    <NanaCard v-else variant="bubble" class="back-full" />
    <NanaCard v-if="param.show_cover && media.has_cover && param.cover_shape != 'circle'" variant="cover" class="under" />
    <NanaCard v-if="param.show_cover && media.has_cover && param.cover_shape == 'circle'" variant="cover_round" class="under" />
    <NanaCard v-if="param.show_cover && media.has_cover && param.cover_shape != 'circle'" variant="cover" class="plate" />
    <NanaCard v-if="param.show_cover && media.has_cover && param.cover_shape == 'circle'" variant="cover_round" class="plate" />
    <Image v-if="param.show_cover && media.has_cover && param.cover_shape != 'circle'" class="cover" :src="media.cover" fit="cover" radius="13" />
    <Image v-if="param.show_cover && media.has_cover && param.cover_shape == 'circle'" class="cover" :src="media.cover" fit="cover" radius="999" />
    <Row class="stack" gap="0" align="center">
      <Col v-if="param.show_cover && media.has_cover" class="room"></Col>
      <Col class="words" gap="4" align="start" justify="center">
        <Row class="full-w" gap="12" align="center">
          <Text class="grow" role="heading" size="19" align="start" max-lines="1" ellipsis>{{ media.title }}</Text>
          <Text class="who" role="meta" size="13" color="text_muted" align="start" max-lines="1" ellipsis>{{ media.artist }}</Text>
        </Row>
        <Text v-if="param.show_lyrics && !param.compact && lyrics.has_lyrics" class="full-w" role="body" size="16" align="start" max-lines="1" ellipsis>{{ lyrics.current }}</Text>
        <Row v-if="param.show_progress && !param.compact" class="full-w" gap="10" align="center">
          <Text role="meta" color="text_muted" max-lines="1">{{ media.position_ms | mm:ss }}</Text>
          <NanaProgress class="grow" :value="media.progress" thickness="6" />
          <Text role="meta" color="text_muted" max-lines="1">{{ media.duration_ms | mm:ss }}</Text>
        </Row>
      </Col>
    </Row>
  </NanaFrame>
</template>

<style scoped>
.card {
  width: fill;
  height: fill;
  padding: 0px;
}
.full-w {
  width: fill;
}
.grow {
  flex-grow: 1;
  flex-shrink: 1;
}
.back {
  position: absolute;
  top: 12px;
  left: 50px;
  right: 8px;
  bottom: 14px;
  padding: 0px;
}
.back-full {
  position: absolute;
  top: 12px;
  left: 0px;
  right: 8px;
  bottom: 14px;
  padding: 0px;
}
.under {
  position: absolute;
  top: 5px;
  left: 5px;
  width: 122px;
  height: 122px;
  padding: 0px;
}
.plate {
  position: absolute;
  top: 0px;
  left: 0px;
  width: 122px;
  height: 122px;
  padding: 0px;
}
.cover {
  position: absolute;
  top: 5px;
  left: 5px;
  width: 112px;
  height: 112px;
  overflow: hidden;
}
.room {
  width: 118px;
  height: 1px;
  flex-shrink: 0;
}
.stack {
  width: fill;
  height: fill;
  padding: 12px 28px 14px 22px;
}
.words {
  height: fill;
  flex-grow: 1;
  flex-shrink: 1;
}
.who {
  max-width: 120px;
  flex-shrink: 0;
}
</style>

<script setup>
defineMeta({
  name: { "zh-CN": "正在播放（Echo 玻璃）", "zh-TW": "現正播放（Echo 玻璃）", "en-US": "Now Playing (Echo Glass)", "ja-JP": "再生中（Echo ガラス）" },
  description: {
    "zh-CN": "展示专辑封面、曲目信息、进度条与当前歌词",
    "zh-TW": "顯示專輯封面、曲目資訊、進度條與目前歌詞",
    "en-US": "Album cover, track metadata, progress bar, and live lyric line",
    "ja-JP": "アルバムアート・曲情報・進行バー・現在の歌詞を表示",
  },
  overrides: "nanatype.now_playing",
  default_size: [460, 128],
  overscan: 14,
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
    <NanaCard variant="veil" class="veil" />
    <NanaProgress v-if="param.show_progress && !param.compact" class="line" :value="media.progress" thickness="2" />
    <Row class="stack" gap="18" align="center">
      <Image v-if="param.show_cover && media.has_cover && param.cover_shape != 'circle'" class="cover" :src="media.cover" fit="cover" radius="0" />
      <Image v-if="param.show_cover && media.has_cover && param.cover_shape == 'circle'" class="cover" :src="media.cover" fit="cover" radius="999" />
      <Col class="grow" gap="2" align="start" justify="center">
        <Text class="full-w" role="heading" align="start" max-lines="1" ellipsis>{{ media.title }}</Text>
        <Text class="full-w" role="caption" color="text_muted" align="start" max-lines="1" ellipsis>{{ media.artist }}</Text>
        <Text v-if="param.show_lyrics && !param.compact && lyrics.has_lyrics" class="full-w" role="body" size="16" align="start" max-lines="1" ellipsis>{{ lyrics.current }}</Text>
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
.veil {
  position: absolute;
  top: -10px;
  left: -14px;
  right: -14px;
  bottom: 0px;
  padding: 0px;
}
.line {
  position: absolute;
  left: 20px;
  right: 20px;
  bottom: 8px;
  height: 2px;
}
.stack {
  width: fill;
  height: fill;
  padding: 4px 26px 16px 20px;
}
.cover {
  width: 88px;
  height: 88px;
  flex-shrink: 0;
  overflow: hidden;
}
</style>

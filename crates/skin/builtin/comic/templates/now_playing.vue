<script setup>
defineMeta({
  name: { "zh-CN": "正在播放（漫画）", "zh-TW": "現正播放（漫畫）", "en-US": "Now Playing (Comic)", "ja-JP": "再生中（コミック）" },
  description: {
    "zh-CN": "展示专辑封面、曲目信息、进度条与当前歌词",
    "zh-TW": "顯示專輯封面、曲目資訊、進度條與目前歌詞",
    "en-US": "Album cover, track metadata, progress bar, and live lyric line",
    "ja-JP": "アルバムアート・曲情報・進行バー・現在の歌詞を表示",
  },
  overrides: "nanatype.now_playing",
  default_size: [460, 128],
  overscan: 8,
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
  <Row v-if="media.has_track" class="root" gap="0" align="center" justify="start">
    <Col v-if="param.show_cover && media.has_cover" class="cover">
      <Image
        v-if="param.cover_shape != 'circle'"
        class="np-cover"
        :src="media.cover"
        fit="cover"
        radius="0"
      />
      <Image
        v-else
        class="np-cover"
        :src="media.cover"
        fit="cover"
        radius="999"
      />
      <NanaCard variant="shot" class="shot" />
    </Col>
    <NanaFrame class="card">
      <Col class="np-info" gap="3" align="start" justify="center">
        <Text class="full-w" role="heading" align="start" max-lines="1" ellipsis>{{ media.title }}</Text>
        <Text class="full-w" role="caption" align="start" max-lines="1" ellipsis>{{ media.artist }}</Text>
        <Text
          v-if="param.show_lyrics && !param.compact && lyrics.has_lyrics"
          class="full-w"
          role="body"
          size="14"
          align="start"
          max-lines="1"
          ellipsis
        >{{ lyrics.current }}</Text>
        <Row
          v-if="param.show_progress && !param.compact"
          class="np-progress-row"
          gap="8"
          align="center"
          justify="start"
        >
          <Text role="meta" max-lines="1">{{ media.position_ms | mm:ss }}</Text>
          <NanaProgress class="flex-1" :value="media.progress" thickness="7" />
          <Text role="meta" max-lines="1">{{ media.duration_ms | mm:ss }}</Text>
        </Row>
      </Col>
    </NanaFrame>
  </Row>
</template>

<style scoped>
.root {
  width: fill;
  height: fill;
}
.card {
  height: fill;
  flex-grow: 1;
  flex-shrink: 1;
  padding: 8px 34px 12px 28px;
}
.cover {
  width: 118px;
  height: 128px;
  flex-shrink: 0;
  margin: 0px -4px 0px 0px;
}
.np-cover {
  position: absolute;
  top: 14px;
  left: 14px;
  width: 86px;
  height: 94px;
  overflow: hidden;
}
.shot {
  position: absolute;
  top: 0px;
  left: 0px;
  width: 122px;
  height: 128px;
}
.np-info {
  width: fill;
  flex-grow: 1;
  flex-shrink: 1;
}
.np-progress-row {
  width: fill;
  margin: 4px 0px 0px 0px;
}
.full-w {
  width: fill;
}
.flex-1 {
  flex-grow: 1;
}
</style>

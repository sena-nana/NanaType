<script setup>
defineMeta({
  name: { "zh-CN": "正在播放（ADV）", "zh-TW": "現正播放（ADV）", "en-US": "Now Playing (ADV)", "ja-JP": "再生中（ADV）" },
  description: {
    "zh-CN": "展示专辑封面、曲目信息、进度条与当前歌词",
    "zh-TW": "顯示專輯封面、曲目資訊、進度條與目前歌詞",
    "en-US": "Album cover, track metadata, progress bar, and live lyric line",
    "ja-JP": "アルバムアート・曲情報・進行バー・現在の歌詞を表示",
  },
  overrides: "nanatype.now_playing",
  default_size: [460, 128],
  overscan: 16,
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
    <NanaCard variant="band_hard" class="back" />
    <Image
      v-if="param.show_cover && media.has_cover && param.cover_shape != 'circle'"
      class="bleed"
      :src="media.cover"
      fit="cover"
    />
    <NanaCard v-if="param.show_cover && media.has_cover && param.cover_shape != 'circle'" variant="melt" class="melt" />
    <Row class="stack" gap="18" align="center" justify="start">
      <Col v-if="param.show_cover && media.has_cover && param.cover_shape != 'circle'" class="room"></Col>
      <Image
        v-if="param.show_cover && media.has_cover && param.cover_shape == 'circle'"
        class="np-cover"
        :src="media.cover"
        fit="cover"
        radius="999"
      />
      <Col class="np-info" gap="4" align="start" justify="center">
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
          <NanaProgress class="flex-1" :value="media.progress" thickness="14" />
          <Text role="meta" max-lines="1">{{ media.duration_ms | mm:ss }}</Text>
        </Row>
      </Col>
    </Row>
  </NanaFrame>
</template>

<style scoped>
.card {
  width: fill;
  height: fill;
  padding: 0px 60px 0px 0px;
}
.stack {
  width: fill;
  height: fill;
  margin: 0px 0px 0px 18px;
}
.back {
  position: absolute;
  top: -1px;
  left: -14px;
  right: -60px;
  bottom: 0px;
  padding: 0px;
}
.bleed {
  position: absolute;
  top: 2px;
  left: 0px;
  bottom: 0px;
  width: 168px;
  overflow: hidden;
}
.melt {
  position: absolute;
  top: 2px;
  left: 0px;
  bottom: 0px;
  width: 169px;
  padding: 0px;
}
.room {
  width: 112px;
  height: 1px;
  flex-shrink: 0;
}
.np-cover {
  width: 88px;
  height: 88px;
  flex-shrink: 0;
  overflow: hidden;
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

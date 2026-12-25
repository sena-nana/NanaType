<script setup>
defineMeta({
  name: { "zh-CN": "正在播放（蜡笔画）", "zh-TW": "現正播放（蠟筆畫）", "en-US": "Now Playing (Crayon)", "ja-JP": "再生中（クレヨン画）" },
  description: {
    "zh-CN": "展示专辑封面、曲目信息、进度条与当前歌词",
    "zh-TW": "顯示專輯封面、曲目資訊、進度條與目前歌詞",
    "en-US": "Album cover, track metadata, progress bar, and live lyric line",
    "ja-JP": "アルバムアート・曲情報・進行バー・現在の歌詞を表示",
  },
  overrides: "nanatype.now_playing",
  default_size: [490, 160],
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
    <Row class="stack" gap="10" align="center" justify="start">
      <Col v-if="param.show_cover && media.has_cover" class="seat" align="center" justify="center">
        <Image
          v-if="param.cover_shape != 'circle'"
          class="np-cover"
          :src="media.cover"
          fit="cover"
          radius="2"
        />
        <Image
          v-else
          class="np-cover"
          :src="media.cover"
          fit="cover"
          radius="999"
        />
        <NanaCard v-if="param.cover_shape != 'circle'" variant="frame" class="frame" />
      </Col>
      <Col class="np-info" gap="3" align="start" justify="center">
        <Text class="np-title" role="heading" color="text" align="start" max-lines="1" ellipsis>{{ media.title }}</Text>
        <Text class="np-title" role="caption" size="13" align="start" max-lines="1" ellipsis>{{ media.artist }}</Text>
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
          <NanaProgress variant="stroke" class="flex-1" :value="media.progress" thickness="10" />
          <Text role="meta" max-lines="1">{{ media.duration_ms | mm:ss }}</Text>
        </Row>
      </Col>
    </Row>
    <NanaCard variant="notes" class="notes" />
  </NanaFrame>
</template>

<style scoped>
.card {
  width: fill;
  height: fill;
  padding: 4px 24px 4px 8px;
}
.stack {
  width: fill;
  height: fill;
}
.seat {
  position: relative;
  width: 114px;
  height: 114px;
  flex-shrink: 0;
}
.np-cover {
  width: 92px;
  height: 92px;
  flex-shrink: 0;
  overflow: hidden;
}
.frame {
  position: absolute;
  top: 0px;
  left: 0px;
  width: 114px;
  height: 114px;
  padding: 0px;
}
.notes {
  position: absolute;
  top: 4px;
  right: 0px;
  width: 80px;
  height: 62px;
  padding: 0px;
}
.np-title {
  width: fill;
  margin: 0px 84px 0px 0px;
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

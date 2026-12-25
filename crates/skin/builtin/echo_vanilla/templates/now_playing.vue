<script setup>
defineMeta({
  name: { "zh-CN": "正在播放（Echo 原版）", "zh-TW": "現正播放（Echo 原版）", "en-US": "Now Playing (Echo Vanilla)", "ja-JP": "再生中（Echo オリジナル）" },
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
    <NanaCard variant="bar" class="back" />
    <NanaProgress v-if="param.show_progress && !param.compact" variant="rule" class="rule" :value="media.progress" thickness="4" />
    <Row class="stack" gap="24" align="center">
      <Image v-if="param.show_cover && media.has_cover && param.cover_shape != 'circle'" class="cover" :src="media.cover" fit="cover" radius="0" />
      <Image v-if="param.show_cover && media.has_cover && param.cover_shape == 'circle'" class="disc" :src="media.cover" fit="cover" radius="999" />
      <Col v-if="!param.show_cover || !media.has_cover" class="edge"></Col>
      <Col class="grow" gap="4" align="start" justify="center">
        <Text class="full-w" role="heading" size="18" align="start" max-lines="1" ellipsis>{{ media.title }}</Text>
        <Col class="inner" gap="6" align="start">
          <Text v-if="param.show_lyrics && !param.compact && lyrics.has_lyrics" class="full-w" role="body" size="19" align="start" max-lines="1" ellipsis>{{ lyrics.current }}</Text>
          <Row class="full-w" gap="10" align="center" justify="space_between">
            <Text class="grow" role="meta" size="13" color="text_muted" align="start" max-lines="1" ellipsis>{{ media.artist }}</Text>
            <Text v-if="param.show_progress && !param.compact" class="fix" role="meta" size="13" color="text_muted" max-lines="1">{{ media.position_ms | mm:ss }} / {{ media.duration_ms | mm:ss }}</Text>
          </Row>
        </Col>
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
.fix {
  flex-shrink: 0;
}
.back {
  position: absolute;
  inset: 0px;
  padding: 0px;
}
.edge {
  width: 1px;
  height: 1px;
  flex-shrink: 0;
}
.rule {
  position: absolute;
  top: 0px;
  left: 0px;
  right: 0px;
  height: 4px;
}
.stack {
  width: fill;
  height: fill;
  padding: 4px 24px 0px 0px;
}
.cover {
  width: 124px;
  height: fill;
  flex-shrink: 0;
  overflow: hidden;
}
.disc {
  width: 96px;
  height: 96px;
  margin: 0px 0px 0px 16px;
  flex-shrink: 0;
  overflow: hidden;
}
.inner {
  width: fill;
  padding: 0px 0px 0px 14px;
}
</style>

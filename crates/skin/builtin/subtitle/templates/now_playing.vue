<script setup>
defineMeta({
  name: { "zh-CN": "正在播放（字幕）", "zh-TW": "現正播放（字幕）", "en-US": "Now Playing (Subtitle)", "ja-JP": "再生中（字幕）" },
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
    <NanaCard v-if="param.show_cover && media.has_cover && param.cover_shape != 'circle'" variant="cover" class="plate" />
    <NanaCard v-if="param.show_cover && media.has_cover && param.cover_shape == 'circle'" variant="cover_round" class="plate" />
    <Image v-if="param.show_cover && media.has_cover && param.cover_shape != 'circle'" class="cover" :src="media.cover" fit="cover" radius="0" />
    <Image v-if="param.show_cover && media.has_cover && param.cover_shape == 'circle'" class="cover" :src="media.cover" fit="cover" radius="999" />
    <Row class="stack" gap="0" align="center">
      <Col v-if="param.show_cover && media.has_cover" class="room"></Col>
      <Col class="grow" gap="3" align="start" justify="center">
        <Row class="full-w" gap="14" align="center">
          <Text class="grow" role="custom:small" color="accent" size="18" align="start" max-lines="1" ellipsis>{{ media.title }}</Text>
          <Text class="who" role="custom:small" color="accent" size="15" align="start" max-lines="1" ellipsis>{{ media.artist }}</Text>
        </Row>
        <Text v-if="param.show_lyrics && !param.compact && lyrics.has_lyrics" class="full-w" role="custom:small" size="23" align="start" max-lines="1" ellipsis>{{ lyrics.current }}</Text>
        <NanaProgress v-if="param.show_progress && !param.compact" class="bar" :value="media.progress" thickness="10" />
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
.plate {
  position: absolute;
  top: 14px;
  left: 10px;
  width: 100px;
  height: 100px;
  padding: 0px;
}
.cover {
  position: absolute;
  top: 17px;
  left: 13px;
  width: 94px;
  height: 94px;
  overflow: hidden;
}
.room {
  width: 122px;
  height: 1px;
  flex-shrink: 0;
}
.stack {
  width: fill;
  height: fill;
  padding: 8px 12px 8px 10px;
}
.bar {
  width: fill;
  margin: 6px 0px 0px 0px;
}
.who {
  max-width: 130px;
  flex-shrink: 0;
}
</style>

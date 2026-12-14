<script setup>
defineMeta({
  name: { "zh-CN": "正在播放", "en-US": "Now Playing" },
  description: {
    "zh-CN": "展示专辑封面、曲目信息、进度条与当前歌词",
    "en-US": "Album cover, track metadata, progress bar, and live lyric line",
  },
  default_size: [460, 128],
  overscan: 8,
  fit: "scale",
  supports_vertical: false,
});

defineParams({
  show_cover: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示专辑封面", "en-US": "Show album art" },
  },
  show_lyrics: {
    type: "bool",
    default: true,
    name: { "zh-CN": "内嵌当前歌词", "en-US": "Show current lyric" },
  },
  show_progress: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示播放进度条", "en-US": "Show progress bar" },
  },
  cover_shape: {
    type: "enum",
    default: "rounded",
    name: { "zh-CN": "封面形状", "en-US": "Cover shape" },
    options: [
      { id: "rounded", name: { "zh-CN": "圆角方形", "en-US": "Rounded" } },
      { id: "circle", name: { "zh-CN": "圆形黑胶", "en-US": "Vinyl circle" } },
    ],
  },
  compact: {
    type: "bool",
    default: false,
    name: { "zh-CN": "紧凑布局", "en-US": "Compact layout" },
  },
});

definePresets({
  card: {
    name: { "zh-CN": "标准卡片", "en-US": "Card" },
    order: 1,
    values: { show_cover: true, show_lyrics: true, show_progress: true, cover_shape: "rounded", compact: false },
  },
  compact: {
    name: { "zh-CN": "紧凑迷你", "en-US": "Compact" },
    order: 2,
    values: { show_cover: true, show_lyrics: false, show_progress: false, compact: true },
  },
  vinyl: {
    name: { "zh-CN": "黑胶唱片", "en-US": "Vinyl" },
    order: 3,
    values: { show_cover: true, show_lyrics: true, show_progress: true, cover_shape: "circle", compact: false },
  },
});
</script>

<template>
  <NanaFrame v-if="media.has_track" class="np-card">
    <Row class="np-row" gap="14" align="center" justify="start">
      <Image
        v-if="param.show_cover && media.has_cover && param.cover_shape != 'circle'"
        class="np-cover"
        :src="media.cover"
        fit="cover"
        radius="12"
      />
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
          <NanaProgress class="flex-1" :value="media.progress" thickness="4" />
          <Text role="meta" max-lines="1">{{ media.duration_ms | mm:ss }}</Text>
        </Row>
      </Col>
    </Row>
  </NanaFrame>
</template>

<style scoped>
.np-card {
  width: fill;
  height: fill;
  padding: 12px 14px;
}
.np-row {
  width: fill;
  height: fill;
}
.np-cover {
  width: 96px;
  height: 96px;
  overflow: hidden;
}
.np-info {
  width: fill;
  flex-grow: 1;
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

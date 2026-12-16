<script setup>
defineMeta({
  name: { "zh-CN": "正在播放（夜色）", "zh-TW": "現正播放（夜色）", "en-US": "Now Playing (Night)", "ja-JP": "再生中（ナイト）" },
  description: {
    "zh-CN": "夜色霓虹灯管风格的正在播放卡片",
    "zh-TW": "夜色霓虹燈管風格的現正播放卡片",
    "en-US": "Neon sign style Now Playing card",
    "ja-JP": "ネオンサイン風の再生中カード",
  },
  overrides: "nanatype.now_playing",
  default_size: [460, 128],
  overscan: 10,
  fit: "scale",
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
      { id: "rounded", name: { "zh-CN": "圆角", "zh-TW": "圓角", "en-US": "Rounded", "ja-JP": "角丸" } },
      { id: "circle", name: { "zh-CN": "圆形", "zh-TW": "圓形", "en-US": "Circle", "ja-JP": "円形" } },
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
    name: { "zh-CN": "紧凑横条", "zh-TW": "緊湊橫條", "en-US": "Compact", "ja-JP": "コンパクト" },
    order: 2,
    values: { show_cover: true, show_lyrics: false, show_progress: false, cover_shape: "rounded", compact: true },
  },
  vinyl: {
    name: { "zh-CN": "黑胶唱片", "zh-TW": "黑膠唱片", "en-US": "Vinyl", "ja-JP": "レコード" },
    order: 3,
    values: { show_cover: true, show_lyrics: true, show_progress: true, cover_shape: "circle", compact: false },
  },
});
</script>

<template>
  <NanaFrame v-if="media.has_track" class="night-np-card">
    <Col class="night-np-stack" gap="8">
      <Row class="night-np-row" gap="12" align="center">
        <Image
          v-if="param.show_cover && media.has_cover && param.cover_shape != 'circle'"
          class="night-np-cover"
          :src="media.cover"
          fit="cover"
          radius="8"
        />
        <Image
          v-if="param.show_cover && media.has_cover && param.cover_shape == 'circle'"
          class="night-np-cover"
          :src="media.cover"
          fit="cover"
          radius="999"
        />
        <Col class="night-np-meta" gap="4">
          <Row class="full-w" gap="8" justify="space_between" align="center">
            <Text class="flex-1" role="heading" max-lines="1" ellipsis>{{ media.title }}</Text>
            <NanaBadge v-if="media.app_name" variant="accent" :text="media.app_name" />
          </Row>
          <Text v-if="!param.compact" role="caption" max-lines="1" ellipsis>// {{ media.artist }}</Text>
          <Text
            v-if="param.show_lyrics && lyrics.has_lyrics"
            role="body"
            size="14"
            max-lines="1"
            ellipsis
          >{{ lyrics.current }}</Text>
        </Col>
      </Row>
      <Row v-if="param.show_progress" class="full-w" gap="8" align="center">
        <Text role="meta">{{ media.position_ms | mm:ss }}</Text>
        <NanaProgress class="flex-1" :value="media.progress" thickness="3" />
        <Text role="meta">{{ media.duration_ms | mm:ss }}</Text>
      </Row>
    </Col>
  </NanaFrame>
</template>

<style scoped>
.night-np-card {
  width: fill;
  height: fill;
  /* Clear of the neon tube the frame draws about 10 px in from its edge. */
  padding: 18px 24px;
}
.night-np-stack {
  width: fill;
  height: fill;
}
.night-np-row {
  width: fill;
  flex-grow: 1;
}
.night-np-cover {
  width: 60px;
  height: 60px;
}
.night-np-meta {
  width: fill;
  flex-grow: 1;
}
.full-w {
  width: fill;
}
.flex-1 {
  flex-grow: 1;
}
</style>

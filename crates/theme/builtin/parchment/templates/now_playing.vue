<script setup>
defineMeta({
  name: { "zh-CN": "正在播放（羊皮纸）", "zh-TW": "現正播放（羊皮紙）", "en-US": "Now Playing (Parchment)", "ja-JP": "再生中（羊皮紙）" },
  description: {
    "zh-CN": "羊皮纸卷轴与金线边框风格的正在播放卡片",
    "zh-TW": "羊皮紙卷軸與金線邊框風格的現正播放卡片",
    "en-US": "Gilt-lined vellum style Now Playing card",
    "ja-JP": "羊皮紙と金枠スタイルの再生中カード",
  },
  overrides: "nanatype.now_playing",
  default_size: [460, 128],
  overscan: 8,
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
  <NanaFrame v-if="media.has_track" class="parchment-np-card">
    <Row class="parchment-np-row" gap="14" align="center">
      <Col class="parchment-np-meta" gap="4">
        <Text role="heading" max-lines="1" ellipsis>{{ media.title }}</Text>
        <Text v-if="!param.compact" role="caption" max-lines="1" ellipsis>{{ media.artist }} — {{ media.album }}</Text>
        <Text
          v-if="param.show_lyrics && lyrics.has_lyrics"
          role="body"
          size="14"
          max-lines="1"
          ellipsis
        >「{{ lyrics.current }}」</Text>
        <Row v-if="param.show_progress" class="full-w" gap="8" align="center">
          <NanaProgress class="flex-1" :value="media.progress" thickness="2" />
          <Text role="meta">{{ media.position_ms | mm:ss }} / {{ media.duration_ms | mm:ss }}</Text>
        </Row>
      </Col>
      <Box v-if="param.show_cover && media.has_cover" surface="card" class="parchment-np-cover-frame">
        <Image
          v-if="param.cover_shape != 'circle'"
          class="fill-box"
          :src="media.cover"
          fit="cover"
          radius="3"
        />
        <Image
          v-if="param.cover_shape == 'circle'"
          class="fill-box"
          :src="media.cover"
          fit="cover"
          radius="999"
        />
      </Box>
    </Row>
  </NanaFrame>
</template>

<style scoped>
.parchment-np-card {
  width: fill;
  height: fill;
  padding: 14px 22px 14px 26px;
}
.parchment-np-row {
  width: fill;
  height: fill;
}
.parchment-np-meta {
  width: fill;
  flex-grow: 1;
}
.parchment-np-cover-frame {
  width: 84px;
  height: 84px;
  padding: 4px;
}
.fill-box {
  width: fill;
  height: fill;
}
.full-w {
  width: fill;
}
.flex-1 {
  flex-grow: 1;
}
</style>

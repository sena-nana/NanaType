<script setup>
defineMeta({
  name: { "zh-CN": "歌词显示", "zh-TW": "歌詞顯示", "en-US": "Lyrics", "ja-JP": "歌詞表示" },
  description: {
    "zh-CN": "支持双行、单行与多行滚动的通用歌词模板",
    "zh-TW": "支援雙行、單行與多行捲動的通用歌詞範本",
    "en-US": "Universal lyrics overlay supporting dual, single, and scrolling lines",
    "ja-JP": "2行・1行・スクロール表示に対応した汎用歌詞テンプレート",
  },
  default_size: [620, 200],
  overscan: 12,
  supports_vertical: false,
});

defineParams({
  mode: {
    type: "enum",
    default: "dual",
    name: { "zh-CN": "显示模式", "zh-TW": "顯示模式", "en-US": "Display mode", "ja-JP": "表示モード" },
    options: [
      { id: "dual", name: { "zh-CN": "双行歌词", "zh-TW": "雙行歌詞", "en-US": "Dual line", "ja-JP": "2行表示" } },
      { id: "single", name: { "zh-CN": "单行歌词", "zh-TW": "單行歌詞", "en-US": "Single line", "ja-JP": "1行表示" } },
      { id: "scroll", name: { "zh-CN": "多行滚动", "zh-TW": "多行捲動", "en-US": "Scrolling list", "ja-JP": "スクロールリスト" } },
    ],
  },
  show_secondary: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示译文/罗马音", "zh-TW": "顯示譯文/羅馬音", "en-US": "Show translation / romaji", "ja-JP": "訳詞・ローマ字を表示" },
  },
});
</script>

<template>
  <NanaFrame v-if="lyrics.has_lyrics" class="lyrics-surface">
    <Col class="lyrics-stack" gap="6" align="center" justify="center">
      <RichText
        v-if="param.mode != 'scroll'"
        class="full-w"
        :bind="lyrics.current_doc"
        role="body"
        reveal-mode="lyrics_word_sync"
        max-lines="2"
      />
      <Text
        v-if="param.mode == 'dual' && param.show_secondary && lyrics.has_secondary"
        class="full-w"
        role="caption"
        align="center"
        max-lines="1"
        ellipsis
      >{{ lyrics.secondary }}</Text>
      <template
        v-if="param.mode == 'scroll' && lyrics.has_synced"
        v-for="line in lyrics.lines"
        :key="line.text"
        class="lyrics-scroll-list"
        gap="6"
        max-items="16"
      >
        <Col class="full-w" gap="2" align="center" justify="center">
          <Text
            v-if="line.active"
            class="lyrics-active"
            role="heading"
            size="19"
            align="center"
            max-lines="1"
            ellipsis
          >{{ line.text }}</Text>
          <Text
            v-if="line.active && param.show_secondary && line.secondary"
            class="full-w"
            role="caption"
            size="13.5"
            align="center"
            max-lines="1"
            ellipsis
          >{{ line.secondary }}</Text>
          <Text
            v-if="!line.active"
            class="full-w"
            role="caption"
            size="14.5"
            align="center"
            max-lines="1"
            ellipsis
          >{{ line.text }}</Text>
        </Col>
      </template>
      <Text
        v-if="param.mode == 'scroll' && !lyrics.has_synced"
        class="full-w"
        role="body"
        size="18"
        align="center"
        max-lines="2"
        ellipsis
      >{{ lyrics.current }}</Text>
    </Col>
  </NanaFrame>
</template>

<style scoped>
.lyrics-surface {
  width: fill;
  height: fill;
  padding: 14px 20px;
}
.lyrics-stack {
  width: fill;
  height: fill;
}
.lyrics-scroll-list {
  width: fill;
  flex-grow: 1;
}
.lyrics-active {
  width: fill;
  color: var(--accent);
}
.full-w {
  width: fill;
}
</style>

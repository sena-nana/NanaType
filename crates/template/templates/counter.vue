<script setup>
defineMeta({
  name: { "zh-CN": "计数器", "zh-TW": "計數器", "en-US": "Counter", "ja-JP": "カウンター" },
  description: {
    "zh-CN": "大号显示手动计数（如死亡次数），可附带弹幕关键词统计",
    "zh-TW": "大字顯示手動計數（如死亡次數），可附帶彈幕關鍵詞統計",
    "en-US": "A big manual count (deaths, wins…) with optional chat keyword counts",
    "ja-JP": "手動カウント（デス数など）を大きく表示し、コメントのキーワード集計も添えられます",
  },
  default_size: [320, 340],
  overscan: 10,
});

defineParams({
  show_counter: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示计数器", "zh-TW": "顯示計數器", "en-US": "Show the counter", "ja-JP": "カウンターを表示" },
  },
  show_keywords: {
    type: "bool",
    default: true,
    name: { "zh-CN": "显示关键词统计", "zh-TW": "顯示關鍵詞統計", "en-US": "Show keyword counts", "ja-JP": "キーワード集計を表示" },
  },
  value_size: {
    type: "number",
    default: 56,
    min: 24,
    max: 120,
    step: 1,
    name: { "zh-CN": "数字字号", "zh-TW": "數字字號", "en-US": "Number size", "ja-JP": "数字のサイズ" },
  },
});

definePresets({
  counter: {
    name: { "zh-CN": "只显示计数", "zh-TW": "只顯示計數", "en-US": "Counter only", "ja-JP": "カウントのみ" },
    order: 1,
    values: { show_counter: true, show_keywords: false },
  },
  keywords: {
    name: { "zh-CN": "只显示关键词", "zh-TW": "只顯示關鍵詞", "en-US": "Keywords only", "ja-JP": "キーワードのみ" },
    order: 2,
    values: { show_counter: false, show_keywords: true },
  },
});
</script>

<template>
  <NanaFrame class="counter-card">
    <Col class="counter-stack" gap="10">
      <Col v-if="param.show_counter" class="full-w" gap="2" align="center">
        <Text
          v-if="stream.counter.has_label"
          role="meta"
          color="text_muted"
          align="center"
          max-lines="1"
          ellipsis
        >{{ stream.counter.label }}</Text>
        <Text
          role="heading"
          :size="param.value_size"
          align="center"
        >{{ stream.counter.value | int }}</Text>
      </Col>
      <template
        v-if="param.show_keywords && chat.has_keywords"
        v-for="kw in chat.keywords"
        :key="kw.word"
        class="kw-list"
        gap="6"
        max-items="8"
      >
        <Col class="full-w" gap="3">
          <Row class="full-w" gap="8" align="center">
            <Text class="flex-shrink-1" role="body" max-lines="1" ellipsis>{{ kw.word }}</Text>
            <Text role="meta" color="accent">{{ kw.count | int }}</Text>
          </Row>
          <NanaProgress class="full-w" :value="kw.share" thickness="5" />
        </Col>
      </template>
    </Col>
  </NanaFrame>
</template>

<style scoped>
.counter-card {
  width: fill;
  height: fill;
  padding: 14px 16px;
}
.counter-stack {
  width: fill;
  height: fill;
}
.kw-list {
  width: fill;
  flex-grow: 1;
  overflow: hidden;
}
.full-w {
  width: fill;
}
.flex-shrink-1 {
  flex-grow: 1;
  flex-shrink: 1;
}
</style>

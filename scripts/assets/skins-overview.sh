#!/usr/bin/env bash
# Development tool only: renders docs/skins-preview.png (the dialogue of every
# built-in skin) and docs/skins-widgets-preview.webp (six of its widgets).
# macOS, needs ImageMagick (`magick`).
#
#   scripts/assets/skins-overview.sh [work-dir]
#
# Renders already in <work-dir> are used as they are; delete one to redo it.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
work="${1:-$(mktemp -d)}"; mkdir -p "$work"; work="$(cd "$work" && pwd)"
cd "$root"
# The bundled WenKai subset lacks characters such as 薇.
font="/System/Library/Fonts/Hiragino Sans GB.ttc"
skins=(halo:光环 vanilla:香草 livechat:直播弹幕 night:夜色 terminal:终端 machine_learning:机器学习
  adv:ADV rpg:RPG窗口 pixel:掌机像素 comic:漫画 bubble:气泡 parchment:羊皮纸 ink:水墨 crayon:蜡笔画
  love_letter:情书 forest:森林精灵 sakura:樱花 gothic:蔷薇哥特 celestial:星月魔法 tidal:潮汐水族馆
  lantern:朱砂华灯 citrus:柠檬汽水 subtitle:字幕 sonnet:十四行诗
  echo_vanilla:Echo原版 echo_glass:Echo玻璃 echo_bubble:Echo气泡 echo_void:Echo虚空)

cargo build -q -p nanatype --example snapshots
cargo test -q -p nanatype --test scene_visual_review --no-run
review="$root/$(ls -t target/debug/deps/scene_visual_review-* | grep -v '\.' | head -1)"
export root work review
render() {
  local id="$1" dir="$work/$1"
  [ -f "$dir/done" ] && return
  rm -rf "$dir"; mkdir -p "$dir"
  NANATYPE_SNAPSHOT_TRANSPARENT=1 NANATYPE_SNAPSHOT_SCALE=2 NANATYPE_SNAPSHOT_VIEWS=display \
    target/debug/examples/snapshots "$dir" "nanatype.$id" zh-CN >"$dir/log" 2>&1
  (cd app && NANATYPE_SKIN_GALLERY_DIR="$dir" NANATYPE_SKIN_GALLERY_SCALE=1 \
    NANATYPE_SKIN_GALLERY_ONLY="nanatype.$id" "$review" every_builtin_skin >>"$dir/log" 2>&1)
  touch "$dir/done"
}
export -f render
for s in "${skins[@]}"; do printf '%s\0' "${s%%:*}"; done | xargs -0 -n1 -P4 bash -c 'render "$1"' _

backdrop() {
  case "$1" in
    night|terminal|machine_learning|adv|gothic|celestial|tidal|subtitle|sonnet|echo_glass) echo '#3a4152' ;;
    *) echo '#dfe4ec' ;;
  esac
}
titled() { # <label> <picture> <dst>
  magick -size 664x34 xc:'#eef1f6' -font "$font" -pointsize 20 -fill '#1f2430' -gravity west \
    -annotate +8+0 "$1" "$2" -append "$3"
}
dialogues=(); widgets=()
for s in "${skins[@]}"; do
  id="${s%%:*}"; name="${s#*:}"; dir="$work/$id"; bg="$(backdrop "$id")"
  magick "$dir/display.png" -resize 640x184 -background "$bg" -gravity center -extent 664x200 "$dir/dialogue.png"
  titled "$name" "$dir/dialogue.png" "$dir/dialogue-cell.png"
  dialogues+=("$dir/dialogue-cell.png")

  # Two columns over the ticker, each picture at the same scale.
  stack() { # <dst> <template>...
    local dst="$1" files=() t; shift
    for t in "$@"; do [ -f "$dir/${id}__$t.png" ] && files+=("$dir/${id}__$t.png"); done
    [ "${#files[@]}" -eq 0 ] && return
    magick "${files[@]}" -background none -gravity center -append "$dst"
  }
  stack "$dir/left.png" clock countdown
  stack "$dir/right.png" gift_alert now_playing goal_bar
  # Subtitle and Echo-Live Void have no such widgets.
  [ -f "$dir/right.png" ] || continue
  magick "$dir/left.png" "$dir/right.png" -background none -gravity center +append "$dir/body.png"
  magick "$dir/body.png" "$dir/${id}__ticker.png" -background none -gravity center -append \
    -resize 648x348 -background "$bg" -gravity center -extent 664x360 "$dir/widgets.png"
  titled "$name" "$dir/widgets.png" "$dir/widgets-cell.png"
  widgets+=("$dir/widgets-cell.png")
done
sheet() { local dst="$1"; shift; magick montage -font "$font" "$@" -tile 2x -geometry +6+6 -background '#eef1f6' "$dst"; }
sheet "$work/dialogues.png" "${dialogues[@]}"
sheet "$work/widgets.png" "${widgets[@]}"
magick "$work/dialogues.png" -strip -depth 8 -define png:compression-level=9 docs/skins-preview.png
magick "$work/widgets.png" -strip -quality 88 docs/skins-widgets-preview.webp

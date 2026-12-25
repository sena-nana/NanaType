# 装饰图的参考与源文件

本文记录参考来源、版权边界和可重建文件。馆藏图片只用于观察结构、比例与线条；仓库装饰是重新绘制的 SVG，不裁贴、不逐像素描摹，也不随应用分发馆藏原图。

## 来源与设计落点

| 主题 | 参考 | 重新绘制的内容 |
| --- | --- | --- |
| 羊皮纸 | [Armagh 装帧样式](https://armaghrobinsonlibrary.co.uk/decorative-bookbinding-styles/)、[Huntington 装帧记录](https://hdl.huntington.org/digital/collection/p15150coll7/id/77524/)、[V&A Leman Binding](https://www.vam.ac.uk/blog/caring-for-our-collections/the-leman-binding) | 双压线、角部叶簇和连续茎；不使用照片 |
| 蔷薇哥特 | [The Met Ornamental Window](https://www.metmuseum.org/art/collection/search/466633)（Public Domain） | 早期版本的十二瓣花窗与尖拱；现在改为碎玻璃与蔷薇，不再使用花窗 |
| 星月魔法 | [The Met Astrolabe](https://www.metmuseum.org/art/collection/search/923639)（Public Domain） | 早期版本的同心刻度与星图；现在的圆盘改为魔法阵与星轨，不再使用刻度 |
| 森林精灵 | [Haeckel Filicinae](https://commons.wikimedia.org/wiki/File:Haeckel_Filicinae.jpg)、[Smithsonian Maidenhair Fern](https://www.si.edu/object/maidenhair-fern%3Achndm_1939-85-71)（CC0） | 羽状小叶、叶脉、收尖叶片和卷芽，作风格化装饰 |
| 潮汐水族馆 | [Haeckel Discomedusae](https://commons.wikimedia.org/wiki/File:Haeckel_Discomedusae_18.jpg)、[Smithsonian 水母图版](https://library.si.edu/image-gallery/108984) | 薄透伞膜、放射管、伞缘垂片和错落触须；现由着色器绘制，不再使用插图 |
| 朱砂华灯 | [The Met Lantern](https://www.metmuseum.org/art/collection/search/51039)（Public Domain） | 朱砂灯体、金骨架、梅花、珠结和流苏，不复刻原器形 |
| 柠檬汽水 | [USDA Meyer 柠檬图](https://commons.wikimedia.org/wiki/File:Pomological_Watercolor_POM00006424_(cropped).jpg) | 果肉汁囊、果皮孔、叶脉和包装风格，不采用原水彩 |

查阅日期：2026-10-17。具体权利以链接的媒体记录为准。新增 `parchment/ornament.svg` 与 `sakura/ornament.svg` 为原创、CC0-1.0，无外链、字体或下载素材；原水墨馆藏授权记录保持不变。

## 文件与许可

- `crates/skin/builtin/<主题>/ornament.svg`：可编辑源，只在仓库保存；打包脚本跳过 SVG 和点文件，不进入安装包或导出包。
- `ornament.png`：两倍尺寸透明纹理，由受限 WGSL 的 `sample0` 读取，512×640。
- `artwork.wgsl`：绘制底色、框体、材质、光线并合成装饰；没有新增执行权限。
- `still.png`：同一生产 GPU 代理烘焙的静态完整画面；运行时和 `.ntpkg` 只使用 PNG。

六套仍是一个 WGSL、零作者参数、零装饰节点，沿用既有资源校验、继承、导入/导出和缓存预算。源图细节见 [skin-ornament-details.png](skin-ornament-details.png)。

## 组件插图

情书、水墨、星月魔法、潮汐水族馆的 `props/*.webp`，以及掌机像素的 `hearts.webp`，是原创矢量图，CC0-1.0，无外部素材；例外是水墨的 `sprig.webp`，它截取自同目录的 `bamboo.png`，沿用该图的授权（见 `ink/ART-LICENSE.txt`）。由 `scripts/assets/skin-props.py` 绘制并输出两倍尺寸的 WebP，需要 `rsvg-convert` 和 ImageMagick。朱砂华灯的灯笼图由 `scripts/assets/lantern-props.py` 绘制。

```bash
python3 scripts/assets/skin-props.py [皮肤 …]
```

光环、樱花、森林精灵、蔷薇哥特、柠檬汽水的 `props/*.webp` 同为原创矢量图，CC0-1.0，由 `scripts/assets/skin-props-art/` 里的 `art.js` 绘制，另需 `cwebp`。森林的蕨叶取自本仓库的 `fern.webp`，樱花的 `mist.webp` 是同目录 `ornament.png` 的模糊版本。气泡、漫画、RPG 窗口、终端、掌机像素的其余 `props/*.webp` 由同目录的 `pages.js` 绘制；漫画的拟声字用系统里的 Hiragino Sans 排成图形。直播弹幕、蜡笔画、十四行诗的 `props/*.webp` 也由它绘制：直播弹幕的数字与 LIVE 用系统里的 Helvetica Neue，十四行诗的诗句是莎士比亚第十八首（公有领域），用随包的 Tangerine（OFL）排成图形。`*_order.webp` 记录花瓣或羽片脱落的次序，必须无损。

```bash
node scripts/assets/skin-props-art/build.cjs [皮肤 | 皮肤/图名 …]
```

## 重建

```powershell
python scripts/assets/build-skin-ornaments.py
npm install --prefix scripts/assets
node scripts/assets/render-skin-ornaments.cjs
cargo run -p nanatype --example skin_artwork -- crates/skin/builtin
python scripts/assets/package-artwork-sample.py
```

依赖固定在 `scripts/assets/package.json` 与 `scripts/assets/requirements.txt`；Python 只需标准库。重新编译后烘焙图和纹理才会进入资源。果肉细节使用固定种子，重复生成不依赖当前时间。

## 总览图

`skins-preview.png` 和 `skins-widgets-preview.webp` 由应用实际渲染后拼成。改了内置皮肤的外观后重新生成（macOS，需要 ImageMagick）：

```bash
scripts/assets/skins-overview.sh
```

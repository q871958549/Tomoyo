# 母版像素契约 (Master-Pixel Contract)

> 目的：长图、截图、拼图一旦"糊"，必须能定位到具体哪一步降了采样，而不是靠猜。
> 唯一事实源：`crates/tomoyo-core/src/pixel_contract.rs`。

## 1. 契约

**凡是要落盘、进剪贴板、进贴图内存、进合并画布的像素，一律等于源像素。**
缩放只能发生在"显示"这一侧，并且必须按角色走下面三档预算。

| 角色 | 用途 | 预算 | 代码入口 |
|---|---|---|---|
| Master | 保存 / 剪贴板 / 贴图内存 / 合并输出 | 边长 ≤ `MAX_MASTER_EDGE`(24000)、总像素 ≤ `MAX_MASTER_PIXELS`(64M)，否则 1:1 | `image_master::decode_master_rgba` / `decode_master_bgra` |
| Preview | 预览条、结果面板、拼图工作台 | 长边 ≤ `PREVIEW_MAX_EDGE`(3840) | `image_decode::decode_image_rgba_bounded` |
| Thumb | 列表缩略图、图标 | ≤ 160 px | `wic_thumb::decode_image_thumbnail_wic` |

## 2. 唯一允许的缩放

1. 源图超出 Master 硬预算（边长 24000 / 64M 像素）—— 内存保护，不可协商；
2. 画面确实只是预览 —— 不得回写任何持久化通道；
3. 用户显式选择导出尺寸（如拼图工作台的 `max_dim`）—— 调用方必须自行告知。

第 1 类（预算溢出）必然写一行审计；第 3 类由调用方自证（拼图预览不写日志，避免刷屏）：
`logs/pixel_contract.log` → `downscale site=... src=WxH out=WxH`。

## 3. 落地约定

- 新增任何"读取图片"的代码，先问：它最终会不会被保存/复制/贴图？
  - 会 → 必须走 `image_master`，禁止传 3840/2160 这类预览常量；
  - 不会 → 才可以用 bounded / thumbnail 解码。
- 禁止在 Rust 里再写字面量 3840 / 2160 / 8192 / 64_000_000，统一引用 `pixel_contract`。
- 方形上限（`max_w` + `max_h`）对长图是灾难：优先用"长边上限"，其次才算总像素。

## 4. 回归门禁

- `cargo test -p tomoyo-core` 中的 `tall_png_keeps_every_source_row`：5000 px 高的长图母版解码必须仍是 5000 px，同时证明旧 3840 预览口径会把它压到 3840。
- `pixel_contract::tests`：1920×12000 / 16384×1920 / 1080×16000 必须 is_identity；只有超预算才允许缩。

## 5. 显示层配套（已完成）

贴图窗口过去把整图塞进 ≤4096 的窗口用 `StretchDIBits` 拉伸，长图会被竖向压扁。
现已改为**视口 + 源矩形裁剪**（`pin_view.rs`）：窗口只画可视段，滚动换位，
缩放只改缩放系数、永不改变宽高比；长图默认按可读宽度铺满并纵向滚动。

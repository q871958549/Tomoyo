# Chrome 长截图回归

Linux 主检查会在构建后运行 `scripts/capture/run.sh`。脚本启动独立的 Xvfb、会话总线、临时主目录与 Chrome 配置，只使用仓库内的测试页。测试脚本无需访问个人浏览器、桌面或剪贴板。

## 校验范围

- **手动**移动指针切换相邻卡片的高亮，逐次滚轮滚到底。
- **自动**点击长截图工具条的「自动」，由程序驱动浏览器滚动。
- **恢复**撤销已拼接的内容，跳到没有重叠的页面，再退回重叠区继续滚动。

每次先清空虚拟桌面的剪贴板。测试从 Chrome 的固定位置读取四段画面，按页面坐标直接组成参考图。读取 Tomoyo 实际复制的图像，并把 CSS 指定的悬停底色还原成白色。随后逐像素核对 760 × 1680 的结果，包括全部 20 张卡片、延迟加载的色块和固定的页眉页脚。尺寸差一像素也会失败。

## 本地运行

需要 Google Chrome、Xvfb、xdotool、dbus-run-session，以及系统 Python 3 的 PyGObject、GTK 3、Pillow 和 python-xlib。Ubuntu 软件包列表见 [Linux 主检查](../../.github/workflows/ci.yml)。从仓库根目录执行以下命令。

```sh
cargo build --release --workspace
scripts/capture/run.sh
```

支持把可执行文件目录作为第一个参数。可用 `CHROME_BIN` 指定浏览器路径，或用 `KEEP_CAPTURE_TEST=1` 在本地保留临时目录、参考图和结果图。

| 可选环境变量 | 验证方式 |
|---|---|
| `CAPTURE_CASES='text translate'` | 在长图工具条点击取字和翻译。检查离线识别结果、剪贴板文本、送入翻译窗口的文本及窗口打开。需已安装识别引擎并构建插件界面，翻译服务可能收到测试页文字。 |
| `CAPTURE_LATENCY=1` | 分别测量放大镜、拖框、矩形标注的 24 次独立输入到窗口重绘通知的耗时，再以约 200 Hz 发送 100 次移动。 |

重绘通知无法衡量物理屏幕的显示帧率。测试仅把延迟作为对照数据。Wayland 的屏幕授权、远程控制切换、PipeWire 分辨率协商仍需在独立的 KDE 会话验证。运行时按需启用 `TOMOYO_SCROLL_TRACE=1` 可记录每次匹配和暂停的原因，无需写入截图内容。

# 汉化补丁目录

这里只允许存放可分发的汉化内容，不放 Euphoria HD 日文版或其他游戏原始文件。

## 允许的布局

- `ysbin/`：从汉化补丁合法提取、转换后的 GBK YU-RIS 脚本；构建时叠加到用户自备的 HD 日文版数据上。
- `translate.json`：供 `yu-cli --translate` 使用的中文运行时翻译表。
- `fonts/`：许可明确允许再分发的中文补丁字体，并附对应许可证。当前 `NotoSansCJKsc-Regular.otf` 使用 SIL OFL-1.1，见 `fonts/OFL.txt`。
- `README.md`：本说明及后续汉化来源、转换方法记录。

## 禁止提交

- `euphoriaHD.exe`、`乐园.exe`、任何 DLL 或 Windows 注入组件。
- `pac/`、YPF/YBN 日文原件、CG、立绘、语音、音乐、影片和存档。
- E-mote PSB/MDF、每游戏密钥，以及来源不明的字体。
- 从用户游戏目录生成的完整构建目录。

`patch/ysbin/` 是汉化脚本的唯一例外；不要把整包 `bn.ypf` 当作“汉化补丁”提交，因为它同时包含日文原始脚本。

构建脚本会把用户自备的 HD 日文版复制到临时 RomFS，再叠加本目录的汉化内容，最终生成 NSP。原始游戏不会写入 Git。汉化启动器内数据的提取尚未完成，不能用本目录单独生成可运行游戏。

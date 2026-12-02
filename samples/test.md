# Feather 快速上手

Feather 是一个 **轻量** 文本编辑器：Rust + Direct2D 原生渲染，启动快、内存低。

## 功能

- 纯文本编辑：UTF-8 / UTF-16 / GBK 自动识别
- 语法高亮：tree-sitter 增量解析
- 插件：油猴式 JavaScript（QuickJS 沙箱）
- Markdown 预览与导出

## 代码示例

```python
def hello(name: str) -> str:
    return f"Hello, {name}!"
```

> 提示：Ctrl+Shift+P 打开 Markdown 预览。

| 语言 | 高亮 | 格式化 |
| --- | --- | --- |
| Python | 是 | black |
| Rust | 是 | rustfmt |
| JSON | 是 | 内置 |

任务列表：

- [x] 编辑内核
- [x] 语法高亮
- [ ] 更多插件

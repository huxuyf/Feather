# 替代系统记事本（IFEO 接管）说明

Feather 本身**不写入**任何 IFEO 注册表项，运行、安装、卸载过程都不会修改该位置。本说明提供给希望把系统「记事本」入口指向 Feather 的用户手动执行，并提供完整撤销步骤。

> 适用范围：Windows 10 / 11 的经典记事本（`notepad.exe`）。部分系统版本、Microsoft Store 版记事本或启用了「应用执行别名」的环境可能不受 IFEO 影响。

## 原理

Windows 在启动可执行文件前会查询：

```
HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\notepad.exe
```

其中的 `Debugger` 值会替代实际执行的程序。把该值指向 Feather 后，系统调用 `notepad.exe`（包括双击 `.txt`）即启动 Feather。

- 需要管理员权限写入 `HKEY_LOCAL_MACHINE`。
- 该键只影响 `notepad.exe` 的启动，不改变文件关联本身。
- Windows 功能更新可能重置该键。

## 安装（手动执行）

把下面内容保存为 `feather-notepad.reg`，将 `C:\\Tools\\Feather\\feather.exe` 替换为你的实际路径（反斜杠需写成 `\\`），然后双击导入或以管理员身份执行：

```reg
Windows Registry Editor Version 5.00

[HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\notepad.exe]
"Debugger"="C:\\Tools\\Feather\\feather.exe"
```

命令行等价写法（管理员 PowerShell）：

```powershell
$key = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\notepad.exe'
New-Item -Path $key -Force | Out-Null
Set-ItemProperty -Path $key -Name Debugger -Value 'C:\Tools\Feather\feather.exe'
```

## 撤销

同样保存为 `.reg` 并导入：

```reg
Windows Registry Editor Version 5.00

[HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\notepad.exe]
"Debugger"=-
```

或管理员 PowerShell：

```powershell
$key = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\notepad.exe'
Remove-ItemProperty -Path $key -Name Debugger -ErrorAction SilentlyContinue
```

## 风险与注意

1. 写入前请按上面的「撤销」步骤先备份/确认可回退；也可用 `reg export` 导出该键。
2. `Debugger` 指向的路径必须存在且可执行，否则记事本无法启动。
3. 系统更新、安全软件或「重置应用」可能删除/覆盖该键，需要重新设置。
4. 部分系统版本（尤其 UWP/Store 版记事本）不经过 IFEO，仍会打开系统记事本。
5. Feather 运行时保持注册表只读；本页内容仅为操作文档，不存在自动写入的开关。

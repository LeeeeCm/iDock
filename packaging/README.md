# 构建与发布

## 本地体验版更新

在仓库根目录运行 `pwsh -File packaging/Update-Preview.ps1`。脚本构建 Rust Release，按哈希安装到当前用户的独立体验版目录，并同步桌面和开始菜单。已有验收过的构建时可传入 `-Executable <iDock.exe 的路径>` 跳过编译。

自启动开启时同步启动目录中的 iDock.lnk，关闭时保持该文件不存在。脚本不改注册表或 Windows 的启动应用设置。遇到同名冲突会停止，写入失败会回滚。重复运行时 `Changed = 0` 表示无需修改。

更新后正常退出旧实例，再从桌面快捷方式启动并核对进程路径。脚本本身不终止运行中的 iDock。运行 `pwsh -File tests/preview-links.ps1` 可在隔离目录验证切换和回滚。

## 本地构建

在 Windows x64 准备 Rust stable MSVC、Visual Studio C++ 构建工具、.NET 8 SDK、PowerShell 7。以下命令在仓库根目录执行。无需私钥即可构建离线安装包。

```powershell
pwsh -File packaging/Test-Build.ps1
dotnet tool install wix --version 5.0.2 --tool-path .artifacts/wix --allow-roll-forward
./.artifacts/wix/wix.exe extension add WixToolset.BootstrapperApplications.wixext/5.0.2
pwsh -File packaging/Build-Installer.ps1 -Wix ./.artifacts/wix/wix.exe
```

输出在 `dist/`。构建脚本会先打包含 Rust 主程序和 Inter 许可的 MSI，再封装为单个 EXE。若需本地免安装包，可单独运行 `packaging/Build-Rust.ps1`。发布页仅保留 EXE。

## 发布前

1. 核对 `rust/Cargo.toml`、Rust 更新模块的版本、`src/iDock.csproj` 的 Version 和 InformationalVersion，以及控件项目的 Version。使用三段数字版本号，标签不加前缀。
2. 更新 `packaging/RELEASE.md`、README 下载链接和测试记录。模板中保留 `{VERSION}` 和 `{SHA256}`。
3. 推送到 main，确认 Build 成功。从 Actions 选择 Release，分支为 main，输入版本。只有明确需要重发当前版本时才勾选 replace。同版本不会向既有客户端提示升级。

## 签名

- 生成独立的 ECDSA P-256 密钥。将公钥的 SubjectPublicKeyInfo 编码为 Base64 放在 `src/update-key.spki`，随客户端一起编译。
- 将 PKCS#8 私钥的 Base64 值保存为 GitHub 的 release 环境机密 `IDOCK_UPDATE_KEY`。仅允许 main 部署到此环境。不要把密钥写入命令行、源码、日志或构建产物。保留受保护的恢复副本。
- 不要随意替换密钥。已安装客户端只信任内置公钥，换钥前应使用原密钥发布支持迁移的版本。

签名使用 SHA-256 和 IEEE P1363 格式。签名输入为 UTF-8 编码的四行，依次为 `iDock/win-x64/v1`、版本、十进制字节数和小写 SHA-256。行间使用 LF，末尾不换行。元数据及签名存入发布说明的 `idock-update-v1` HTML 注释，勿手工删除。

## 自动化与故障处理

推送和拉取请求触发只读 Build。手动触发 Release 后，工作流检查版本、运行测试、构建离线 EXE、签名并用客户端公钥验签。发布后从公开地址重新下载，校验安装包及标签。

同版本替换先上传候选包并回读验证，再交换附件名并更新说明与标签。公开回读通过后才移除前一个附件。若因网络故障中止，先核查当前标签、发布说明和各附件的摘要，保留可恢复的旧附件，不要直接覆盖。

可在构建后用 `tests/bin/Release/net8.0-windows/DockChecks.exe --verify-online 0.0.3` 核对公开清单。要检查指定文件，使用 `--verify-update <版本> <含签名的发布说明文件> <安装程序路径>`。

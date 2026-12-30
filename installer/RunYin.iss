; 润音 RunYin — Windows x64 Inno Setup 6 安装脚本
; 编译命令: "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" installer\RunYin.iss

#define MyAppName "润音 RunYin"
#define MyAppVersion "1.1.0"
#define MyAppPublisher "RunYin Open Source (liuccc6)"
#define MyAppURL "https://github.com/liuccc6/RunYin"
#define MyAppExeName "RunYin.exe"

[Setup]
AppId={{8F6E3D29-5C4A-4B18-A9C7-4D7E21F06B91}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
AppUpdatesURL={#MyAppURL}/releases
DefaultDirName={autopf}\RunYin
DefaultGroupName={#MyAppName}
AllowNoIcons=yes
LicenseFile=..\LICENSE
OutputDir=..\release
OutputBaseFilename=RunYin-v{#MyAppVersion}-Windows-x64-Setup
SetupIconFile=..\icons\icon.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
UninstallDisplayName={#MyAppName} (本地无损音乐播放器)
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "default"; MessagesFile: "compiler:Default.isl"

[Messages]
SetupWindowTitle=安装 — %1
WelcomeLabel1=欢迎使用 [name] 安装向导
WelcomeLabel2=本向导将在您的电脑上安装 [name/ver] — 纯 Rust 原生本地无损音乐播放器。%n%n支持 FLAC / WAV / APE / DTS-WAV / DSD 等 16 种格式、WASAPI 声卡直通与 60fps 无框卡拉OK桌面歌词。%n%n建议先关闭正在运行的润音播放器再继续。
ButtonNext=下一步(&N) >
ButtonBack=< 上一步(&B)
ButtonCancel=取消
ButtonInstall=立即安装(&I)
ButtonFinish=完成(&F)
SelectDirLabel3=安装程序将把 [name] 安装到以下文件夹（支持自定义安装路径）：
SelectDirBrowseLabel=点击「下一步」继续，或点击「浏览」选择其他安装目录。
ButtonBrowse=浏览(&R)...
SelectTasksLabel2=请选择您希望安装的附加快捷方式：
ReadyLabel1=安装程序已准备好在您的电脑上安装 [name]。
FinishedHeadingLabel=[name] 安装完成！
FinishedLabelNoIcons=[name] 已成功安装到您的电脑。
FinishedLabel=[name] 已成功安装到您的电脑。您可以通过桌面或开始菜单快捷方式启动润音。
ClickFinish=点击「完成」退出安装向导。

[CustomMessages]
CreateDesktopIcon=创建桌面快捷方式（推荐）
LaunchApp=立即启动 润音 RunYin 无损音乐播放器
AdditionalIcons=附加快捷方式：

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\release\RunYin.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "installed.flag"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{group}\卸载 {#MyAppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchApp}"; Flags: nowait postinstall skipifsilent runasoriginaluser

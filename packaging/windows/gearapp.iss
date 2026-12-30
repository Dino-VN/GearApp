; Inno Setup installer script for GearApp (Windows x64)
; Installs per-user into %LOCALAPPDATA%\Programs\GearApp so in-app auto-updates
; can safely replace gearapp.exe without requiring UAC elevation.

#ifndef MyAppVersion
  #define MyAppVersion "2.0.0"
#endif

; The program to install, built and signed by build-setup.ps1.
#ifndef Program
  #define Program "..\..\dist\windows\gearapp.exe"
#endif

; build-setup.ps1 -Trial: another app to Windows, so it can be tried beside an installed GearApp.
#ifdef Trial
  #define MyAppName "GearApp Trial"
  #define MyAppId "{{3C1E0F52-6B7D-4C0A-8E19-5D2A94B7C6E1}"
#else
  #define MyAppName "GearApp"
  #define MyAppId "{{7D9E2C1B-5A8F-4E36-9B42-81F0C3E4A7D2}"
#endif

[Setup]
AppId={#MyAppId}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher=Dino-VN
AppPublisherURL=https://github.com/Dino-VN/GearApp
AppSupportURL=https://github.com/Dino-VN/GearApp/issues
AppUpdatesURL=https://github.com/Dino-VN/GearApp/releases
DefaultDirName={localappdata}\Programs\{#MyAppName}
DefaultGroupName=GearApp
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=..\..\dist
OutputBaseFilename={#StringChange(MyAppName, " ", "-")}-{#MyAppVersion}-windows-x64-setup
SetupIconFile=..\..\assets\icons\gearapp.ico
UninstallDisplayIcon={app}\gearapp.exe
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
WizardImageFile=GearAppWizard.bmp
WizardSmallImageFile=GearAppWizardSmall.bmp
WizardImageStretch=no
DisableWelcomePage=no
DisableDirPage=no
AppVerName={#MyAppName} {#MyAppVersion}
VersionInfoVersion={#MyAppVersion}.0
VersionInfoProductName=GearApp
VersionInfoDescription=Native HID control center for gaming mice and keyboards
VersionInfoCopyright=Copyright (c) Dino-VN
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; The window only hides when asked to close, so a running GearApp has to be ended.
CloseApplications=force
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

#ifndef Trial
[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Additional shortcuts:"
Name: "startup"; Description: "Launch GearApp automatically at Windows startup (minimized in tray)"; GroupDescription: "Startup:"
#endif

[Files]
Source: "{#Program}"; DestDir: "{app}"; Flags: ignoreversion restartreplace uninsrestartdelete

; What installers before 2.0.0 put beside gearapp.exe is inside it now.
[InstallDelete]
Type: files; Name: "{app}\vcruntime140.dll"
Type: files; Name: "{app}\assets\models\*.gm3d.enc"
Type: dirifempty; Name: "{app}\assets\models"
Type: dirifempty; Name: "{app}\assets"

#ifndef Trial
[Icons]
Name: "{autoprograms}\GearApp"; Filename: "{app}\gearapp.exe"; AppUserModelID: "com.dino.gearapp"
Name: "{autodesktop}\GearApp"; Filename: "{app}\gearapp.exe"; Tasks: desktopicon; AppUserModelID: "com.dino.gearapp"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "GearApp"; ValueData: """{app}\gearapp.exe"" --background"; Flags: uninsdeletevalue; Tasks: startup
#endif

[Run]
Filename: "{app}\gearapp.exe"; Description: "Launch GearApp"; Flags: nowait postinstall skipifsilent

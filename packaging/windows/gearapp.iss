; Inno Setup installer script for GearApp (Windows x64)
; Installs per-user into %LOCALAPPDATA%\Programs\GearApp so in-app auto-updates
; can safely replace gearapp.exe without requiring UAC elevation.

#ifndef MyAppVersion
  #define MyAppVersion "0.4.0"
#endif

[Setup]
AppId={{7D9E2C1B-5A8F-4E36-9B42-81F0C3E4A7D2}
AppName=GearApp
AppVersion={#MyAppVersion}
AppPublisher=Dino-VN
AppPublisherURL=https://github.com/Dino-VN/GearApp
AppSupportURL=https://github.com/Dino-VN/GearApp/issues
AppUpdatesURL=https://github.com/Dino-VN/GearApp/releases
DefaultDirName={localappdata}\Programs\GearApp
DefaultGroupName=GearApp
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=..\..\dist
OutputBaseFilename=GearApp-{#MyAppVersion}-windows-x64-setup
SetupIconFile=..\..\assets\icons\gearapp.ico
UninstallDisplayIcon={app}\gearapp.exe
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
WizardImageFile=GearAppWizard.bmp
WizardSmallImageFile=GearAppWizardSmall.bmp
WizardImageStretch=no
WizardSmallImageStretch=no
DisableWelcomePage=no
DisableDirPage=no
AppVerName=GearApp {#MyAppVersion}
VersionInfoVersion={#MyAppVersion}.0
VersionInfoProductName=GearApp
VersionInfoDescription=Native HID control center for ATK gaming devices
VersionInfoCopyright=Copyright (c) Dino-VN
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Additional shortcuts:"
Name: "startup"; Description: "Launch GearApp automatically at Windows startup (minimized in tray)"; GroupDescription: "Startup:"

[Files]
Source: "..\..\target\release\gearapp.exe"; DestDir: "{app}"; Flags: ignoreversion restartreplace uninsrestartdelete

[Icons]
Name: "{autoprograms}\GearApp"; Filename: "{app}\gearapp.exe"; AppUserModelID: "com.dino.gearapp"
Name: "{autodesktop}\GearApp"; Filename: "{app}\gearapp.exe"; Tasks: desktopicon; AppUserModelID: "com.dino.gearapp"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "GearApp"; ValueData: """{app}\gearapp.exe"" --background"; Flags: uninsdeletevalue; Tasks: startup

[Run]
Filename: "{app}\gearapp.exe"; Description: "Launch GearApp"; Flags: nowait postinstall skipifsilent

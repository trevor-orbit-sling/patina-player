; Per-user installer for Windows 10 and 11 on x86_64. Built by scripts/package-windows.py, which passes
; AppVersion, NumericVersion, SourceExe, OutputDir and OutputName.
#define AppName "Patina Player"
#define AppExe "patina-player-native.exe"
#define AppUrl "https://github.com/trevor-orbit-sling/patina-player"
#define Root "..\.."

[Setup]
; Windows recognises upgrades by this id. Never change it.
AppId={{7E0C5C1B-3F0B-4B62-9C55-5B8E3D1A6F42}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Patina Player contributors
AppPublisherURL={#AppUrl}
AppSupportURL={#AppUrl}/issues
AppUpdatesURL={#AppUrl}/releases
VersionInfoVersion={#NumericVersion}
VersionInfoProductTextVersion={#AppVersion}
VersionInfoDescription={#AppName} Setup
; The app is x86_64 only. Setup itself stays 32-bit so that 32-bit Windows can start it and see the message
; below. Windows 11 on ARM runs x86_64 programs, so it is let through; Windows 10 on ARM does not and is refused.
SetupArchitecture=x86
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; The first Windows 10 release. Rust's MSVC target and Slint need Windows 10; CPAL and winit accept older systems.
MinVersion=10.0.10240
; Installs under %LOCALAPPDATA%\Programs without an administrator password.
PrivilegesRequired=lowest
DefaultDirName={autopf}\{#AppName}
DisableProgramGroupPage=yes
LicenseFile={#Root}\LICENSE
SetupIconFile={#Root}\packaging\icons\icon.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
CloseApplications=yes
RestartApplications=no
OutputDir={#OutputDir}
OutputBaseFilename={#OutputName}

[Messages]
WindowsVersionNotSupported=Patina Player needs 64-bit Windows 10 or 11 on an Intel or AMD processor. This version of Windows cannot run it.

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "{#AppExe}"; Flags: ignoreversion
Source: "{#Root}\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "{#Root}\THIRD-PARTY-NOTICES.md"; DestDir: "{app}"; DestName: "THIRD-PARTY-NOTICES.txt"; Flags: ignoreversion
Source: "{#Root}\crates\pp-ui\assets\font-licenses\*"; DestDir: "{app}\font-licenses"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; AppUserModelID: "io.github.trevororbitsling.PatinaPlayer"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; AppUserModelID: "io.github.trevororbitsling.PatinaPlayer"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

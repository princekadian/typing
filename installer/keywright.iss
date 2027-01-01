; Inno Setup script. Installs for the current user, so no administrator rights are needed.
#ifndef AppVersion
  #define AppVersion "1.0.0"
#endif
[Setup]
AppId={{6B0E4B52-5B0B-4B7E-9E55-2C1C1B6E7A31}
AppName=Keywright
AppVersion={#AppVersion}
AppPublisher=Keywright contributors
DefaultDirName={autopf}\Keywright
DefaultGroupName=Keywright
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\dist
OutputBaseFilename=Keywright-{#AppVersion}-setup
SetupIconFile=..\assets\icons\keywright.ico
UninstallDisplayIcon={app}\keywright.exe
LicenseFile=..\LICENSE
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked
[Files]
Source: "..\target\release\keywright.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD_PARTY.html"; DestDir: "{app}"; Flags: ignoreversion
[Icons]
Name: "{group}\Keywright"; Filename: "{app}\keywright.exe"
Name: "{autodesktop}\Keywright"; Filename: "{app}\keywright.exe"; Tasks: desktopicon
[Run]
Filename: "{app}\keywright.exe"; Description: "{cm:LaunchProgram,Keywright}"; Flags: nowait postinstall skipifsilent
; Typing history in %APPDATA%\Keywright is kept on uninstall. The README says how to delete it.

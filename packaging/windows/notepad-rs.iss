; Inno Setup script for NotepadRS (Windows x64)
; Compiled via: iscc /DMyAppVersion=0.1.0 /DBinPath=..\..\target\release\notepad-rs.exe /DIconPath=..\..\dist\notepad-rs.ico /DOutDir=..\..\dist packaging\windows\notepad-rs.iss

#ifndef MyAppVersion
  #define MyAppVersion "0.1.4"
#endif
#ifndef BinPath
  #define BinPath "..\..\target\release\notepad-rs.exe"
#endif
#ifndef IconPath
  #define IconPath "..\..\dist\notepad-rs.ico"
#endif
#ifndef OutDir
  #define OutDir "..\..\dist"
#endif

[Setup]
AppId={{8F6C2B74-4E1B-4C9B-9E3A-1D5D8A9E4412}
AppName=NotepadRS
AppVersion={#MyAppVersion}
AppVerName=NotepadRS {#MyAppVersion}
AppPublisher=NotepadRS Contributors
DefaultDirName={autopf}\NotepadRS
DefaultGroupName=NotepadRS
AllowNoIcons=yes
LicenseFile=..\..\LICENSE
OutputDir={#OutDir}
OutputBaseFilename=notepad-rs-{#MyAppVersion}-windows-x64-setup
SetupIconFile={#IconPath}
UninstallDisplayIcon={app}\notepad-rs.ico
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequiredOverridesAllowed=dialog

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "contextmenu"; Description: "Add 'Open with NotepadRS' to Windows Explorer context menu"; GroupDescription: "System Integration:"
Name: "addtopath"; Description: "Add NotepadRS to user PATH"; GroupDescription: "System Integration:"; Flags: unchecked

[Files]
Source: "{#BinPath}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#IconPath}"; DestDir: "{app}"; DestName: "notepad-rs.ico"; Flags: ignoreversion
Source: "..\..\plugins\examples\*.lua"; DestDir: "{app}\plugins\examples"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README_EN.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\NotepadRS"; Filename: "{app}\notepad-rs.exe"; IconFilename: "{app}\notepad-rs.ico"
Name: "{group}\{cm:UninstallProgram,NotepadRS}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\NotepadRS"; Filename: "{app}\notepad-rs.exe"; IconFilename: "{app}\notepad-rs.ico"; Tasks: desktopicon

[Registry]
; Explorer right-click context menu for any file (current user HKCU works without admin too)
Root: HKCU; Subkey: "Software\Classes\*\shell\NotepadRS"; ValueType: string; ValueName: ""; ValueData: "Open with NotepadRS"; Tasks: contextmenu; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\*\shell\NotepadRS"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\notepad-rs.ico"; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\*\shell\NotepadRS\command"; ValueType: string; ValueName: ""; ValueData: """{app}\notepad-rs.exe"" ""%1"""; Tasks: contextmenu

; Explorer right-click context menu for folders (open as Workspace Explorer)
Root: HKCU; Subkey: "Software\Classes\Directory\shell\NotepadRS"; ValueType: string; ValueName: ""; ValueData: "Open Folder in NotepadRS"; Tasks: contextmenu; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Directory\shell\NotepadRS"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\notepad-rs.ico"; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\Directory\shell\NotepadRS\command"; ValueType: string; ValueName: ""; ValueData: """{app}\notepad-rs.exe"" --folder ""%1"""; Tasks: contextmenu

[Run]
Filename: "{app}\notepad-rs.exe"; Description: "{cm:LaunchProgram,NotepadRS}"; Flags: nowait postinstall skipifsilent

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

; Vietnamese.isl is unofficial: not bundled with Inno Setup. Use it only if it is installed.
#define HaveVietnamese FileExists(CompilerPath + "Languages\Vietnamese.isl")

[Setup]
; Fixed AppId: a later install overwrites the earlier one. Never change this GUID.
AppId={{73A47C4B-68EA-4457-9252-98F6505C25B3}
AppName=Tứ Bảo Bút
AppVersion={#AppVersion}
AppPublisher=duchuynguyen93
DefaultDirName={autopf}\TuBaoBut
DisableProgramGroupPage=yes
; Per user, no administrator rights.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\tubao-but.exe
SetupIconFile=..\crates\tubao-but-app\assets\icon\icon.ico
OutputDir=..\dist
OutputBaseFilename=TuBaoBut-{#AppVersion}-windows-x64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ChangesAssociations=yes
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
#if HaveVietnamese
Name: "vietnamese"; MessagesFile: "compiler:Languages\Vietnamese.isl"
#endif

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\tubao-but.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\tubao-but-mcp.exe"; DestDir: "{app}"; Flags: ignoreversion
; The same files as scripts/collect-licenses.sh.
Source: "..\vendor\wordcraft\LICENSE-MIT"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\vendor\wordcraft\LICENSE-APACHE"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\vendor\wordcraft\NOTICE"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\vendor\wordcraft\ATTRIBUTION.md"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\vendor\wordcraft\assets\fonts\OFL-*.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\packaging\LICENSE-LUCIDE.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Tứ Bảo Bút"; Filename: "{app}\tubao-but.exe"
Name: "{autodesktop}\Tứ Bảo Bút"; Filename: "{app}\tubao-but.exe"; Tasks: desktopicon

[Registry]
; "Open with" for .docx, per user. The default app for .docx is left alone: only our own value is
; added under .docx, and the two keys we own are removed whole at uninstall.
Root: HKCU; Subkey: "Software\Classes\TuBaoBut.docx"; ValueType: string; ValueName: ""; ValueData: "Tài liệu Word"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\TuBaoBut.docx\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\tubao-but.exe,0"
Root: HKCU; Subkey: "Software\Classes\TuBaoBut.docx\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\tubao-but.exe"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\.docx"; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\.docx\OpenWithProgids"; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\.docx\OpenWithProgids"; ValueType: string; ValueName: "TuBaoBut.docx"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\Applications\tubao-but.exe"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "Tứ Bảo Bút"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Applications\tubao-but.exe\SupportedTypes"; ValueType: string; ValueName: ".docx"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\Applications\tubao-but.exe\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\tubao-but.exe"" ""%1"""

[Run]
Filename: "{app}\tubao-but.exe"; Description: "{cm:LaunchProgram,Tứ Bảo Bút}"; Flags: nowait postinstall skipifsilent

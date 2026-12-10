; RTI for Windows: one per-user installer, no administrator rights.
; Installs rti.exe (the engine and command line) and rti-app.exe (the tray
; app) to %LOCALAPPDATA%\Programs\RTI, adds a Start menu entry, starts the
; tray app at sign-in (optional), and puts `rti` on the user's PATH.
; Running a newer installer upgrades in place: same AppId, same folder, the
; running tray app is closed first and started again at the end. Settings,
; the RTI folder and the log are never touched. No uninstall needed.
; The tray app is drawn with Rune, Hex's UI toolkit (engine/app). Its notices
; ship beside it as THIRD_PARTY_NOTICES.md.
; Built in CI: iscc /DVersion=x.y.z /DBin=<folder with the two exes> rti.iss

#ifndef Version
  #define Version "0.2.0"
#endif
#ifndef Bin
  #define Bin "..\..\engine\target\release"
#endif

[Setup]
AppId={{6C1E3E0A-5B7E-4B8E-9D1F-2A7C0E6B9F21}
AppName=RTI
AppVersion={#Version}
AppPublisher=RTI
DefaultDirName={localappdata}\Programs\RTI
DefaultGroupName=RTI
DisableProgramGroupPage=yes
DisableDirPage=yes
PrivilegesRequired=lowest
OutputBaseFilename=RTI-Setup
OutputDir=Output
Compression=lzma2
SolidCompression=yes
ChangesEnvironment=yes
UninstallDisplayIcon={app}\rti-app.exe
CloseApplications=yes

[Files]
Source: "{#Bin}\rti.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Bin}\rti-app.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\THIRD_PARTY_NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Tasks]
Name: "startup"; Description: "Start RTI when I sign in"

[Icons]
Name: "{userprograms}\RTI"; Filename: "{app}\rti-app.exe"
Name: "{userstartup}\RTI"; Filename: "{app}\rti-app.exe"; Tasks: startup

[Registry]
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; ValueData: "{olddata};{app}"; Check: NeedsPath(ExpandConstant('{app}'))

[Run]
Filename: "{app}\rti-app.exe"; Description: "Start RTI"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{cmd}"; Parameters: "/C taskkill /IM rti-app.exe /F"; Flags: runhidden; RunOnceId: "StopApp"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  Exec(ExpandConstant('{cmd}'), '/C taskkill /IM rti-app.exe /F', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Result := '';
end;

function NeedsPath(Dir: string): Boolean;
var
  Path: string;
begin
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', Path) then
    Result := True
  else
    Result := Pos(';' + Uppercase(Dir) + ';', ';' + Uppercase(Path) + ';') = 0;
end;

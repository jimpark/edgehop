; Inno Setup script for the edgehop installer. Build it with `just package-win`,
; which passes the defines below.
;
;   AppVersion  version from Cargo.toml, for example 0.1.3
;   BinDir      folder holding edgehop.exe and edgehop-tray.exe
;   RootDir     repository root, for README.md and LICENSE

#ifndef AppVersion
  #error Pass /DAppVersion=x.y.z
#endif
#ifndef BinDir
  #define BinDir "..\..\target\release"
#endif
#ifndef RootDir
  #define RootDir "..\.."
#endif

[Setup]
; Never change AppId: upgrades and uninstall find edgehop by it.
AppId={{6C1E8B0A-3F57-4D2E-9A41-2B7E5D0C9F13}
AppName=edgehop
AppVersion={#AppVersion}
AppVerName=edgehop {#AppVersion}
AppPublisher=Jim Park
AppPublisherURL=https://github.com/jimpark/edgehop
AppSupportURL=https://github.com/jimpark/edgehop/issues
AppUpdatesURL=https://github.com/jimpark/edgehop/releases
VersionInfoVersion={#AppVersion}
VersionInfoProductVersion={#AppVersion}
; Per-user install: the tray lock, the login entry and the settings are all
; per user, so no admin prompt. {autopf} is %LOCALAPPDATA%\Programs.
PrivilegesRequired=lowest
DefaultDirName={autopf}\edgehop
DisableProgramGroupPage=yes
DefaultGroupName=edgehop
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile={#RootDir}\LICENSE
SetupIconFile={#RootDir}\packaging\windows\edgehop.ico
UninstallDisplayIcon={app}\edgehop.ico
UninstallDisplayName=edgehop
; Closes a running tray app before replacing its files.
CloseApplications=yes
; For the "Add to PATH" task.
ChangesEnvironment=yes
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputBaseFilename=edgehop-v{#AppVersion}-windows-x64-setup

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "addtopath"; Description: "Add the edgehop command to PATH"; Flags: unchecked

[Files]
Source: "{#BinDir}\edgehop.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#BinDir}\edgehop-tray.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RootDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RootDir}\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
; The programs have no icon of their own, so the shortcut and the Apps list use this.
Source: "{#RootDir}\packaging\windows\edgehop.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\edgehop"; Filename: "{app}\edgehop-tray.exe"; Parameters: "--settings"; IconFilename: "{app}\edgehop.ico"; Comment: "Switch Logitech devices at a screen edge"

[Registry]
; The app writes these when "Start edgehop when I log in" is ticked. Remove
; them on uninstall so login doesn't try to start a deleted program.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "edgehop"; Flags: uninsdeletevalue dontcreatekey
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"; ValueType: none; ValueName: "edgehop"; Flags: uninsdeletevalue dontcreatekey

[Run]
Filename: "{app}\edgehop-tray.exe"; Parameters: "--settings"; Description: "Open edgehop"; Flags: nowait postinstall skipifsilent

[Code]
const
  EnvKey = 'Environment';

function PathIndex(const Paths, Dir: string): Integer;
begin
  Result := Pos(';' + Uppercase(Dir) + ';', ';' + Uppercase(Paths) + ';');
end;

procedure AddToPath(const Dir: string);
var
  Paths: string;
begin
  if not RegQueryStringValue(HKCU, EnvKey, 'Path', Paths) then
    Paths := '';
  if PathIndex(Paths, Dir) > 0 then
    exit;
  // Keep the user's style, so RemoveFromPath gives back exactly this value:
  // 'A;B' becomes 'A;B;Dir', and 'A;B;' becomes 'A;B;Dir;'.
  if Paths = '' then
    Paths := Dir
  else if Paths[Length(Paths)] = ';' then
    Paths := Paths + Dir + ';'
  else
    Paths := Paths + ';' + Dir;
  RegWriteExpandStringValue(HKCU, EnvKey, 'Path', Paths);
end;

procedure RemoveFromPath(const Dir: string);
var
  Paths: string;
  I: Integer;
begin
  if not RegQueryStringValue(HKCU, EnvKey, 'Path', Paths) then
    exit;
  I := PathIndex(Paths, Dir);
  if I = 0 then
    exit;
  // The match in ';' + Paths + ';' starts one before Dir, so Dir starts at I
  // in Paths. Remove it with the ';' after it, or, at the end, the one before.
  if I + Length(Dir) <= Length(Paths) then
    Delete(Paths, I, Length(Dir) + 1)
  else if I > 1 then
    Delete(Paths, I - 1, Length(Dir) + 1)
  else
    Paths := '';
  RegWriteExpandStringValue(HKCU, EnvKey, 'Path', Paths);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('addtopath') then
    AddToPath(ExpandConstant('{app}'));
end;

// The uninstaller can't delete a running program. Stop only this copy, not
// one running from somewhere else, such as a build folder.
procedure StopInstalledTray;
var
  ResultCode: Integer;
  Exe: string;
begin
  Exe := ExpandConstant('{app}\edgehop-tray.exe');
  // Quoted for PowerShell: the folder may contain an apostrophe (O'Brien).
  StringChangeEx(Exe, '''', '''''', True);
  Exec(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
    '-NoProfile -NonInteractive -Command "Get-Process edgehop-tray -ErrorAction SilentlyContinue | ' +
    'Where-Object { $_.Path -eq ''' + Exe + ''' } | Stop-Process -Force"',
    '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    StopInstalledTray;
  if CurUninstallStep = usPostUninstall then
    RemoveFromPath(ExpandConstant('{app}'));
end;

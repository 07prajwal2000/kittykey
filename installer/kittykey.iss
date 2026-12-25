; Build from the repo root, after `cargo build --release`:
;   ISCC.exe installer\kittykey.iss          ->  dist\KittyKey-Setup.exe
; /DExeDir=<folder> packages a kittykey.exe built elsewhere (cargo --target-dir).

#ifndef ExeDir
  #define ExeDir "target\release"
#endif
#ifndef Version
  #define Version "0.1.0"
#endif
#define Guid "8F3A6C1E-52B7-4D0A-9E64-1C7B2A95D3F8"
#define RunKey "Software\Microsoft\Windows\CurrentVersion\Run"

[Setup]
AppId={{{#Guid}}
AppName=KittyKey
AppVersion={#Version}
AppPublisherURL=https://github.com/07prajwal2000/kittykey
AppMutex=KittyKeyMutex
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DefaultDirName={localappdata}\Programs\KittyKey
DisableDirPage=no
DisableProgramGroupPage=yes
SourceDir=..
OutputDir=dist
OutputBaseFilename=KittyKey-Setup
SetupIconFile=assets\kittykey.ico
UninstallDisplayIcon={app}\kittykey.exe
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern

[Tasks]
Name: startup; Description: "Start KittyKey when I sign in to Windows"
Name: desktopicon; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "{#ExeDir}\kittykey.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "assets\font\OFL.txt"; DestDir: "{app}"; DestName: "Fredoka-OFL.txt"
Source: "LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"

[Icons]
Name: "{autoprograms}\KittyKey"; Filename: "{app}\kittykey.exe"
Name: "{autodesktop}\KittyKey"; Filename: "{app}\kittykey.exe"; Tasks: desktopicon

[Registry]
; Same value the app's "Start with Windows" writes (src/reg.rs).
Root: HKCU; Subkey: "{#RunKey}"; ValueType: string; ValueName: "KittyKey"; ValueData: """{app}\kittykey.exe"""; Tasks: startup
Root: HKCU; Subkey: "{#RunKey}"; ValueType: none; ValueName: "KittyKey"; Flags: deletevalue; Tasks: not startup
; On uninstall, also remove what the app created itself.
Root: HKCU; Subkey: "{#RunKey}"; ValueType: none; ValueName: "KittyKey"; Flags: dontcreatekey uninsdeletevalue
Root: HKCU; Subkey: "Software\KittyKey"; Flags: dontcreatekey uninsdeletekey

[Run]
Filename: "{app}\kittykey.exe"; Description: "Launch KittyKey now"; Flags: nowait postinstall skipifsilent

[Code]
// Both run before the AppMutex check, so an installed copy closes itself
// instead of the user being asked to.
procedure Quit(Dir: String);
var
  Code: Integer;
begin
  if FileExists(AddBackslash(Dir) + 'kittykey.exe') then
    Exec(AddBackslash(Dir) + 'kittykey.exe', '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

function InitializeSetup: Boolean;
var
  Dir: String;
begin
  if RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{' + '{#Guid}' + '}_is1', 'InstallLocation', Dir) then
    Quit(Dir);
  Result := True;
end;

function InitializeUninstall: Boolean;
begin
  Quit(ExpandConstant('{app}'));
  Result := True;
end;

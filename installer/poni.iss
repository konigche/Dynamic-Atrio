; Dynamic Atrio installer (Inno Setup 6.5.2+, for the PNG wizard images).
;
; Releases ship installer/poni.nsi (NSIS); CI builds this one too as a check.
;
; Build after `cargo build -p poni --release`:
;   iscc installer\poni.iss                      -> dist\Dynamic-Atrio-Setup-0.13.0.exe
;   iscc /DAppVersion=0.2.0 installer\poni.iss   (another version)
;
; Per-user install: no admin rights and no UAC prompt. The app goes to
; %LOCALAPPDATA%\Programs\DynamicAtrio; settings and data stay in
; %APPDATA%\DynamicAtrio and survive uninstalling (only the cache in
; %LOCALAPPDATA%\DynamicAtrio is removed).

#ifndef AppVersion
  #define AppVersion "0.13.0"
#endif
#ifndef ExeSource
  #define ExeSource "..\target\release\poni.exe"
#endif
#define AppName "Dynamic Atrio"
; Folder, data and Run value names (crates/poni/src/paths.rs, autostart.rs).
#define AppDir "DynamicAtrio"
#define AppPublisher "RA Studio"
#define AppExe "poni.exe"
; The island window's class (crates/poni/src/window.rs), used to ask a running copy to quit.
#define IslandClass "DynamicAtrio.Island"

[Setup]
; Never change the AppId: upgrades and the uninstaller find the install by it.
AppId={{B3E0A7C2-5D41-4F8E-9A6B-2C7D1E4F8A90}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppCopyright=Copyright (C) 2026 {#AppPublisher}
VersionInfoVersion={#AppVersion}
VersionInfoCompany={#AppPublisher}
VersionInfoDescription={#AppName} Setup
VersionInfoProductName={#AppName}
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\{#AppDir}
DisableDirPage=yes
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\dist
OutputBaseFilename=Dynamic-Atrio-Setup-{#AppVersion}
SetupIconFile=..\crates\poni\res\poni.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
WizardStyle=modern
; Atrio's mark on the finish page and in the header (tools/make_installer_art.py).
; Setup picks the file closest to its image area: 100%, 150% and 200% scaling.
WizardImageFile=art\wizard-202x386.png,art\wizard-336x643.png,art\wizard-430x824.png
WizardSmallImageFile=art\wizard-small-58.png,art\wizard-small-77.png,art\wizard-small-97.png,art\wizard-small-116.png,art\wizard-small-124.png,art\wizard-small-143.png,art\wizard-small-159.png
Compression=lzma2/max
SolidCompression=yes
; A running copy is asked to quit in PrepareToInstall; Restart Manager is the safety net.
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "autostart"; Description: "Iniciar con Windows"; GroupDescription: "Inicio:"

[Files]
Source: "{#ExeSource}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; Comment: "La isla de Atrio para Windows"

[Registry]
; Same value the app writes from its "Start with Windows" menu item (autostart.rs): the quoted exe path.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "{#AppDir}"; ValueData: """{app}\{#AppExe}"""; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\{#AppExe}"; Description: "Abrir {#AppName}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; Make sure no copy is still running before its files are removed.
Filename: "{sys}\taskkill.exe"; Parameters: "/IM {#AppExe} /F"; Flags: runhidden waituntilterminated; RunOnceId: "StopPoni"
; The notifications identity (tools/avisos-windows.ps1), if it was registered for this folder.
Filename: "powershell.exe"; Parameters: "-NoProfile -NonInteractive -Command ""Get-AppxPackage RAStudio.DynamicAtrio | Remove-AppxPackage"""; Flags: runhidden waituntilterminated; RunOnceId: "RemoveAvisos"

[UninstallDelete]
; Cache and log only (lyrics, poni.log); settings and data in %APPDATA%\DynamicAtrio are kept.
Type: filesandordirs; Name: "{localappdata}\{#AppDir}"

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  WM_CLOSE = $0010;

{ Ask a running copy to quit (it saves its data on the way out); force it if it doesn't within 3 s. }
procedure StopPoni();
var
  I, ResultCode: Integer;
begin
  if FindWindowByClassName('{#IslandClass}') = 0 then
    Exit;
  PostMessage(FindWindowByClassName('{#IslandClass}'), WM_CLOSE, 0, 0);
  for I := 1 to 30 do
  begin
    if FindWindowByClassName('{#IslandClass}') = 0 then
      Exit;
    Sleep(100);
  end;
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/IM {#AppExe} /F', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopPoni();
  Result := '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  { Unticking "Start with Windows" on a reinstall turns it off, even if the app's menu turned it on. }
  if (CurStep = ssPostInstall) and not WizardIsTaskSelected('autostart') then
    RegDeleteValue(HKEY_CURRENT_USER, RunKey, '{#AppDir}');
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  { Runs before [UninstallRun], so a running copy gets the chance to save and quit cleanly. }
  if CurUninstallStep = usUninstall then
    StopPoni();
  { The app may have written the Run value itself; never leave it pointing at a removed exe. }
  if CurUninstallStep = usPostUninstall then
    RegDeleteValue(HKEY_CURRENT_USER, RunKey, '{#AppDir}');
end;

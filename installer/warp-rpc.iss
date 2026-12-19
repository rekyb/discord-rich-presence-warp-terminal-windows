; Inno Setup script for Warp Discord Presence (per-user, no admin rights).
; Build with build-installer.ps1, which passes /DAppVersion=<Cargo version>.
; The Discord Application ID is never stored here; the exe carries a built-in one when built
; with WARP_RPC_CLIENT_ID set, and the user may enter their own on the wizard's ID page.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#define AppName "Warp Discord Presence"
#define AppExe "warp-rpc.exe"
#define AppGuid "41A92B52-71F4-413A-86E6-89C87976B91F"
#define Root RemoveBackslashUnlessRoot(SourcePath) + "\.."

[Setup]
AppId={{{#AppGuid}}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=rekyb
AppPublisherURL=https://github.com/rekyb/discord-rich-presence-warp-terminal-windows
AppSupportURL=https://github.com/rekyb/discord-rich-presence-warp-terminal-windows/issues
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Warp Discord Presence
DisableProgramGroupPage=yes
OutputBaseFilename=WarpDiscordPresence-Setup-{#AppVersion}
SetupIconFile={#Root}\icon\warp.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
LicenseFile={#Root}\LICENSE
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
VersionInfoVersion={#AppVersion}
VersionInfoProductName={#AppName}

[Tasks]
Name: "autostart"; Description: "Start {#AppName} when I sign in to Windows"
Name: "profilehook"; Description: "Add the status hook to my PowerShell profiles (Windows PowerShell and PowerShell 7)"

[Files]
Source: "{#Root}\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\shell\warp_rpc.ps1"; DestDir: "{app}\shell"; Flags: ignoreversion
Source: "{#Root}\shell\warp_rpc.bash"; DestDir: "{app}\shell"; Flags: ignoreversion
Source: "{#Root}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; Parameters: "{code:ClientIdArgs}"; WorkingDir: "{app}"
Name: "{userstartup}\{#AppName}"; Filename: "{app}\{#AppExe}"; Parameters: "{code:ClientIdArgs}"; WorkingDir: "{app}"; Tasks: autostart

[Run]
Filename: "{app}\{#AppExe}"; Parameters: "{code:ClientIdArgs}"; WorkingDir: "{app}"; Description: "Launch {#AppName}"; Flags: nowait postinstall skipifsilent

[Code]
#include "profilehook.iss"

var
  IdPage: TInputQueryWizardPage;
  RemoveProfileHook: Boolean;

// Both Windows PowerShell 5.1 and PowerShell 7 profiles, in the real (maybe redirected) Documents.
function ProfilePath(Index: Integer): String;
begin
  if Index = 0 then
    Result := ExpandConstant('{userdocs}\WindowsPowerShell\Microsoft.PowerShell_profile.ps1')
  else
    Result := ExpandConstant('{userdocs}\PowerShell\Microsoft.PowerShell_profile.ps1');
end;

function EnteredClientId: String;
begin
  Result := '';
  if IdPage <> nil then
    Result := Trim(IdPage.Values[0]);
end;

function IsValidClientId(const Id: String): Boolean;
var
  I: Integer;
begin
  Result := Length(Id) <= 25;
  for I := 1 to Length(Id) do
    if (Id[I] < '0') or (Id[I] > '9') then
      Result := False;
end;

// Shortcut and launch parameters: only pass --client-id when the user typed one.
function ClientIdArgs(Param: String): String;
begin
  if EnteredClientId = '' then
    Result := ''
  else
    Result := '--client-id ' + EnteredClientId;
end;

// Stops running copies so their files can be replaced or removed. The result is ignored on
// purpose: there is usually nothing to stop.
procedure StopRunningCopies;
var
  ResultCode: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/IM {#AppExe} /F', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Sleep(500);
end;

procedure InitializeWizard;
begin
  IdPage := CreateInputQueryPage(wpSelectTasks,
    'Discord Application ID (optional)',
    'Use your own Discord application, or leave this empty.',
    'Leave this empty to use the built-in Application ID. To use your own Discord application, ' +
    'paste its Application ID (digits only) from the Discord Developer Portal.');
  IdPage.Add('Application ID:', False);
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if (IdPage <> nil) and (CurPageID = IdPage.ID) then
  begin
    IdPage.Values[0] := Trim(IdPage.Values[0]);
    if not IsValidClientId(IdPage.Values[0]) then
    begin
      MsgBox('The Application ID must be digits only (up to 25), or empty to use the built-in one.', mbError, MB_OK);
      Result := False;
    end;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopRunningCopies;
  Result := '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  I: Integer;
  HookLine: String;
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('profilehook') then
  begin
    HookLine := '. "' + ExpandConstant('{app}\shell\warp_rpc.ps1') + '"  ' + HookMarker;
    for I := 0 to 1 do
      if not AddHookToFile(ProfilePath(I), HookLine) then
        Log('Could not add the hook to ' + ProfilePath(I));
  end;
end;

// Whether this install added the profile hook. Setup records the selected tasks in the
// uninstall key; read it before the uninstaller deletes that key.
function InstalledWithProfileHook: Boolean;
var
  Tasks: String;
begin
  Result := False;
  if RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{' + '{#AppGuid}' + '}_is1',
    'Inno Setup: Selected Tasks', Tasks) then
    Result := Pos(',profilehook,', ',' + Lowercase(Tasks) + ',') > 0;
end;

function InitializeUninstall: Boolean;
begin
  RemoveProfileHook := InstalledWithProfileHook;
  StopRunningCopies;
  Result := True;
end;

// Only undo the hook when this install added it, so a hook line from install.ps1 (pointing at a
// repo checkout) survives uninstalling a copy that was installed without the hook.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  I: Integer;
begin
  if (CurUninstallStep = usUninstall) and RemoveProfileHook then
    for I := 0 to 1 do
      if not RemoveHookFromFile(ProfilePath(I)) then
        Log('Could not remove the hook from ' + ProfilePath(I));
end;

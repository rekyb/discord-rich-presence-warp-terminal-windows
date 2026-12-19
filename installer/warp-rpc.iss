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
; VersionInfoVersion takes numbers only: drop any "-pre" or "+build" suffix.
#define NumVersion AppVersion
#if Pos("+", NumVersion) > 0
  #define NumVersion Copy(NumVersion, 1, Pos("+", NumVersion) - 1)
#endif
#if Pos("-", NumVersion) > 0
  #define NumVersion Copy(NumVersion, 1, Pos("-", NumVersion) - 1)
#endif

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
VersionInfoVersion={#NumVersion}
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
#include "shortcut.iss"

var
  IdPage: TInputQueryWizardPage;

// Both Windows PowerShell 5.1 and PowerShell 7 profiles, in the real (maybe redirected) Documents.
function ProfilePath(Index: Integer): String;
begin
  if Index = 0 then
    Result := ExpandConstant('{userdocs}\WindowsPowerShell\Microsoft.PowerShell_profile.ps1')
  else
    Result := ExpandConstant('{userdocs}\PowerShell\Microsoft.PowerShell_profile.ps1');
end;

function StartupShortcut: String;
begin
  Result := ExpandConstant('{userstartup}\{#AppName}.lnk');
end;

function HookScript: String;
begin
  Result := ExpandConstant('{app}\shell\warp_rpc.ps1');
end;

// The ID from an existing Startup or Start Menu shortcut (ours or install.ps1's), so an upgrade
// keeps the user's own Application ID. Never logged.
function PreviousClientId: String;
var
  Paths: TArrayOfString;
begin
  SetArrayLength(Paths, 2);
  Paths[0] := StartupShortcut;
  Paths[1] := ExpandConstant('{userprograms}\{#AppName}.lnk');
  Result := ClientIdFromShortcuts(Paths);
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

// Shortcut and launch parameters: only pass --client-id when there is one.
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

// InitializeWizard also runs for silent installs, so the pre-filled ID is kept there too.
procedure InitializeWizard;
begin
  IdPage := CreateInputQueryPage(wpSelectTasks,
    'Discord Application ID (optional)',
    'Use your own Discord application, or leave this empty.',
    'Leave this empty to use the built-in Application ID. To use your own Discord application, ' +
    'paste its Application ID (digits only) from the Discord Developer Portal.');
  IdPage.Add('Application ID:', False);
  IdPage.Values[0] := PreviousClientId;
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

procedure AddProfileHooks;
var
  I: Integer;
  HookLine, Skipped: String;
begin
  HookLine := '. "' + HookScript + '"  ' + HookMarker;
  Skipped := '';
  for I := 0 to 1 do
    case AddHookToFile(ProfilePath(I), HookLine) of
      HookFailed:
        Log('Could not add the hook to ' + ProfilePath(I));
      HookSkippedUtf16:
        begin
          Log('Left the UTF-16 profile alone: ' + ProfilePath(I));
          Skipped := Skipped + ProfilePath(I) + #13#10;
        end;
    end;
  // One message for all skipped profiles, and none in silent installs: /SILENT and /VERYSILENT
  // alone don't suppress message boxes, and an unattended install must never block.
  if (Skipped <> '') and not WizardSilent then
    SuppressibleMsgBox('These PowerShell profiles are saved as UTF-16, so Setup did not change them:' + #13#10 +
      Skipped + #13#10 +
      'To turn on the status hook, add this line to each of them yourself:' + #13#10 + HookLine,
      mbInformation, MB_OK, IDOK);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep <> ssPostInstall then Exit;
  if WizardIsTaskSelected('profilehook') then
    AddProfileHooks;
  // A reinstall with autostart unchecked removes our earlier Startup shortcut (not install.ps1's).
  if not WizardIsTaskSelected('autostart') then
    if DeleteShortcutIfTarget(StartupShortcut, ExpandConstant('{app}\{#AppExe}')) then
      Log('Removed the Startup shortcut from an earlier install.');
end;

// Runs after the user confirmed the uninstall, so cancelling leaves the app running.
// Removes only hook lines pointing at this install's script, whatever tasks were chosen;
// install.ps1's line for a repo checkout stays.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  I: Integer;
begin
  if CurUninstallStep <> usUninstall then Exit;
  StopRunningCopies;
  for I := 0 to 1 do
    case RemoveHookFromFile(ProfilePath(I), HookScript) of
      HookFailed: Log('Could not remove the hook from ' + ProfilePath(I));
      HookSkippedUtf16: Log('Left the UTF-16 profile alone: ' + ProfilePath(I));
    end;
end;

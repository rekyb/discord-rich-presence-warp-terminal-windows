; Inno Setup script for Warp Discord Presence (per-user, no admin rights).
; Build with build-installer.ps1, which passes /DAppVersion=<Cargo version>.
; The Discord Application ID is never stored here; the exe carries a built-in one when built
; with WARP_RPC_CLIENT_ID set, and the user may enter their own on the wizard's ID page.
; build-installer.ps1 passes /DHasBuiltinId=1 for such a build; without it the ID is required.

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
; Setup stopped any running copy, so a silent install or upgrade starts it again when it runs at sign-in.
Filename: "{app}\{#AppExe}"; Parameters: "{code:ClientIdArgs}"; WorkingDir: "{app}"; Flags: nowait; Tasks: autostart; Check: WizardSilent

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

// Windows PowerShell's effective execution policy, read from the registry (see EffectivePsPolicy).
function RegText(RootKey: Integer; const Key, Name: String): String;
var
  D: Cardinal;
begin
  Result := '';
  if RegQueryDWordValue(RootKey, Key, Name, D) then
    Result := IntToStr(D)
  else if not RegQueryStringValue(RootKey, Key, Name, Result) then
    Result := '';
end;

function WindowsPowerShellPolicy: String;
var
  Gpo, Local: String;
begin
  Gpo := 'Software\Policies\Microsoft\Windows\PowerShell';
  Local := 'Software\Microsoft\PowerShell\1\ShellIds\Microsoft.PowerShell';
  Result := EffectivePsPolicy(
    RegText(HKLM, Gpo, 'EnableScripts'), RegText(HKLM, Gpo, 'ExecutionPolicy'),
    RegText(HKCU, Gpo, 'EnableScripts'), RegText(HKCU, Gpo, 'ExecutionPolicy'),
    RegText(HKCU, Local, 'ExecutionPolicy'), RegText(HKLM, Local, 'ExecutionPolicy'));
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
#ifdef HasBuiltinId
  IdPage := CreateInputQueryPage(wpSelectTasks,
    'Discord Application ID (optional)',
    'Use your own Discord application, or leave this empty.',
    'Leave this empty to use the built-in Application ID. To use your own Discord application, ' +
    'paste its Application ID (digits only) from the Discord Developer Portal.');
#else
  IdPage := CreateInputQueryPage(wpSelectTasks,
    'Discord Application ID',
    'This build has no built-in Application ID, so one is required.',
    'Paste the Application ID (digits only) of your Discord application from the Discord ' +
    'Developer Portal.');
#endif
  IdPage.Add('Application ID:', False);
  IdPage.Values[0] := PreviousClientId;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if (IdPage <> nil) and (CurPageID = IdPage.ID) then
  begin
    IdPage.Values[0] := Trim(IdPage.Values[0]);
#ifdef HasBuiltinId
    if not IsValidClientId(IdPage.Values[0]) then
    begin
      MsgBox('The Application ID must be digits only (up to 25), or empty to use the built-in one.', mbError, MB_OK);
      Result := False;
    end;
#else
    if (IdPage.Values[0] = '') or not IsValidClientId(IdPage.Values[0]) then
    begin
      MsgBox('This build has no built-in Application ID. Enter yours: digits only, up to 25.', mbError, MB_OK);
      Result := False;
    end;
#endif
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopRunningCopies;
#ifndef HasBuiltinId
  // Unattended installs never block; the app logs that it needs an ID when it starts.
  if WizardSilent and (EnteredClientId = '') then
    Log('Warning: this build has no built-in Application ID and none was given or found in an earlier install.');
#endif
  Result := '';
end;

// Adds the hook to both profiles. Windows PowerShell's profile is skipped when its execution
// policy would refuse to run it (every new tab would show an error); the policy itself is left
// for the user to change.
procedure AddProfileHooks;
var
  I: Integer;
  HookLine, Policy, Problems: String;
  PolicyBlocked: Boolean;
begin
  HookLine := '. "' + HookScript + '"  ' + HookMarker;
  Problems := '';
  PolicyBlocked := False;
  for I := 0 to 1 do
  begin
    if I = 0 then
    begin
      Policy := WindowsPowerShellPolicy;
      if not PsPolicyRunsProfiles(Policy) then
      begin
        Log('Left the Windows PowerShell profile alone, its execution policy is ' + Policy + ': ' + ProfilePath(I));
        Problems := Problems + ProfilePath(I) + #13#10 +
          '    Windows PowerShell''s execution policy (' + Policy + ') blocks profile scripts.' + #13#10;
        PolicyBlocked := True;
        Continue;
      end;
    end;
    case AddHookToFile(ProfilePath(I), HookLine) of
      HookFailed:
        begin
          Log('Could not add the hook to ' + ProfilePath(I));
          Problems := Problems + ProfilePath(I) + #13#10 + '    Setup could not write this file.' + #13#10;
        end;
      HookSkippedUtf16:
        begin
          Log('Left the UTF-16 profile alone: ' + ProfilePath(I));
          Problems := Problems + ProfilePath(I) + #13#10 + '    It is saved as UTF-16, which Setup does not edit.' + #13#10;
        end;
    end;
  end;
  // One message for every profile left out, and none in silent installs: /SILENT and /VERYSILENT
  // alone don't suppress message boxes, and an unattended install must never block.
  if (Problems = '') or WizardSilent then Exit;
  if PolicyBlocked then
    Problems := Problems + #13#10 + 'To let Windows PowerShell run profile scripts, run this in Windows PowerShell:' + #13#10 +
      '    Set-ExecutionPolicy -Scope CurrentUser RemoteSigned' + #13#10;
  SuppressibleMsgBox('Setup did not add the status hook to these PowerShell profiles:' + #13#10#13#10 +
    Problems + #13#10 +
    'To turn on the status hook, add this line to each profile listed above:' + #13#10 + HookLine,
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

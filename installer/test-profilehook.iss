; Test harness for profilehook.iss and shortcut.iss: compiled and run by test-profilehook.ps1.
; It edits only the files in the folder passed as /CASES=..., never the real profiles or shortcuts,
; then exits from InitializeSetup without installing anything.

[Setup]
AppName=profilehook test
AppVersion=0
PrivilegesRequired=lowest
CreateAppDir=no
Uninstallable=no
OutputBaseFilename=test-profilehook

[Code]
#include "profilehook.iss"
#include "shortcut.iss"

// Splits "a|b|c" into Fields (empty fields kept).
procedure SplitBars(S: String; var Fields: TArrayOfString);
var
  P, N: Integer;
begin
  N := 0;
  repeat
    SetArrayLength(Fields, N + 1);
    P := Pos('|', S);
    if P = 0 then
      Fields[N] := S
    else
    begin
      Fields[N] := Copy(S, 1, P - 1);
      Delete(S, 1, P);
    end;
    N := N + 1;
  until P = 0;
end;

procedure RunCase(Dir: String; const Name: String);
var
  Path, Hook, Script, Id, Policy, Outcome: String;
  Raw: AnsiString;
  Code: Integer;
  Paths, F: TArrayOfString;
begin
  Dir := AddBackslash(Dir);
  // policy-*: <name>.in holds the six registry values for EffectivePsPolicy, separated by "|".
  if Copy(Name, 1, 7) = 'policy-' then
  begin
    if LoadStringFromFile(Dir + Name + '.in', Raw) then
    begin
      SplitBars(Raw, F);
      if GetArrayLength(F) = 6 then
      begin
        Policy := EffectivePsPolicy(F[0], F[1], F[2], F[3], F[4], F[5]);
        if PsPolicyRunsProfiles(Policy) then Outcome := 'run' else Outcome := 'skip';
        SaveStringToFile(Dir + Name + '.out', Policy + '|' + Outcome, False);
      end;
    end;
    Exit;
  end;
  if Copy(Name, 1, 7) = 'lnkdel-' then
  begin
    if DeleteShortcutIfTarget(Dir + Name + '.lnk', Dir + 'OWN.exe') then
      SaveStringToFile(Dir + 'deleted.txt', Name + #13#10, True);
    Exit;
  end;
  if Copy(Name, 1, 6) = 'lnkid-' then
  begin
    SetArrayLength(Paths, 2);
    Paths[0] := Dir + 'missing.lnk';
    Paths[1] := Dir + Name + '.lnk';
    Id := ClientIdFromShortcuts(Paths);
    SaveStringToFile(Dir + Name + '.out', Id, False);
    Exit;
  end;
  // newdir cases go into a folder that doesn't exist yet
  if Pos('newdir', Name) > 0 then
    Path := Dir + 'newdir\' + Name
  else
    Path := Dir + Name;
  if Pos('nonascii', Name) > 0 then
    Script := 'C:\Users\J' + #$00FC + 'rgen\' + #$5DE5 + #$5177 + '\shell\warp_rpc.ps1'
  else
    Script := 'C:\Apps\Warp Discord Presence\shell\warp_rpc.ps1';
  Hook := '. "' + Script + '"  ' + HookMarker;
  if Copy(Name, 1, 4) = 'add-' then
    Code := AddHookToFile(Path, Hook)
  else
    Code := RemoveHookFromFile(Path, Script);
  if Code = HookFailed then
    SaveStringToFile(Dir + 'failed.txt', Name + #13#10, True);
  if Code = HookSkippedUtf16 then
    SaveStringToFile(Dir + 'skipped.txt', Name + #13#10, True);
end;

function InitializeSetup: Boolean;
var
  Dir: String;
  F: TFindRec;
begin
  Dir := ExpandConstant('{param:CASES}');
  // The runner lists case names as empty files in cases\, so missing-file cases can run too.
  if FindFirst(AddBackslash(Dir) + 'cases\*', F) then
  try
    repeat
      if (F.Attributes and FILE_ATTRIBUTE_DIRECTORY) = 0 then
        RunCase(Dir, F.Name);
    until not FindNext(F);
  finally
    FindClose(F);
  end;
  SaveStringToFile(AddBackslash(Dir) + 'done.txt', 'done', False);
  Result := False;
end;

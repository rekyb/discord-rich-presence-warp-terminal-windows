; Test harness for profilehook.iss: compiled and run by test-profilehook.ps1.
; It edits only the files in the folder passed as /CASES=..., never the real profiles,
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

procedure RunCase(const Dir, Name: String);
var
  Path, Hook: String;
  Ok: Boolean;
begin
  // newdir cases go into a folder that doesn't exist yet
  if Pos('newdir', Name) > 0 then
    Path := AddBackslash(Dir) + 'newdir\' + Name
  else
    Path := AddBackslash(Dir) + Name;
  if Pos('nonascii', Name) > 0 then
    Hook := '. "C:\Users\J' + #$00FC + 'rgen\' + #$5DE5 + #$5177 + '\shell\warp_rpc.ps1"  ' + HookMarker
  else
    Hook := '. "C:\Apps\Warp Discord Presence\shell\warp_rpc.ps1"  ' + HookMarker;
  if Copy(Name, 1, 4) = 'add-' then
    Ok := AddHookToFile(Path, Hook)
  else
    Ok := RemoveHookFromFile(Path);
  if not Ok then
    SaveStringToFile(AddBackslash(Dir) + 'failed.txt', Name + #13#10, True);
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

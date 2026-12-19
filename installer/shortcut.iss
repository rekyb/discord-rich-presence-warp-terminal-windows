// Shortcut helpers for the installer and its test harness (WScript.Shell COM).
// The Application ID read from a shortcut is never logged.

// Reads a shortcut's target and arguments. False when the file is missing or unreadable.
function ReadShortcut(const Path: String; var Target, Args: String): Boolean;
var
  Shell, Lnk: Variant;
begin
  Result := False;
  Target := '';
  Args := '';
  if not FileExists(Path) then Exit;
  try
    Shell := CreateOleObject('WScript.Shell');
    Lnk := Shell.CreateShortcut(Path);
    Target := Lnk.TargetPath;
    Args := Lnk.Arguments;
    Result := True;
  except
    Log('Could not read the shortcut ' + Path);
  end;
end;

function IsSpaceChar(C: Char): Boolean;
begin
  Result := (C = ' ') or (C = #9);
end;

// The digits after "--client-id" and at least one space, or '' when there are none.
function ParseClientId(const Args: String): String;
var
  I, N: Integer;
begin
  Result := '';
  I := Pos('--client-id', Args);
  if I = 0 then Exit;
  I := I + Length('--client-id');
  N := Length(Args);
  if (I > N) or not IsSpaceChar(Args[I]) then Exit;
  while (I <= N) and IsSpaceChar(Args[I]) do I := I + 1;
  while (I <= N) and (Args[I] >= '0') and (Args[I] <= '9') do
  begin
    Result := Result + Args[I];
    I := I + 1;
  end;
end;

// The --client-id from the first of Paths' shortcuts that has one, or ''.
function ClientIdFromShortcuts(const Paths: TArrayOfString): String;
var
  I: Integer;
  Target, Args: String;
begin
  Result := '';
  for I := 0 to GetArrayLength(Paths) - 1 do
    if ReadShortcut(Paths[I], Target, Args) then
    begin
      Result := ParseClientId(Args);
      if Result <> '' then Exit;
    end;
end;

// Deletes the shortcut only when it points at Target (case-insensitive), so a shortcut made by
// install.ps1 for a repo checkout stays. Returns True when it was deleted.
function DeleteShortcutIfTarget(const Path, Target: String): Boolean;
var
  LnkTarget, Args: String;
begin
  Result := False;
  if ReadShortcut(Path, LnkTarget, Args) and (AnsiLowerCase(LnkTarget) = AnsiLowerCase(Target)) then
    Result := DeleteFile(Path);
end;

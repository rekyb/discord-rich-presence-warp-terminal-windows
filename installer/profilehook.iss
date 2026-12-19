// Profile hook editing for the installer and its test harness.
// Works on the raw bytes of the profile so everything we don't touch stays exactly as it was:
// encoding, BOM, line endings and any non-UTF-8 text. Only lines ending with the marker are
// removed, and the new hook line is appended as UTF-8.

const
  HookMarker = '# warp-discord-presence';
  // Results of AddHookToFile and RemoveHookFromFile
  HookOk = 0;
  HookFailed = 1;
  HookSkippedUtf16 = 2;

// The UTF-8 byte order mark as a byte string.
function Utf8Bom: AnsiString;
begin
  Result := Utf8Encode(#$FEFF);
end;

function HasUtf8Bom(const S: AnsiString): Boolean;
begin
  Result := (Length(S) >= 3) and (Ord(S[1]) = $EF) and (Ord(S[2]) = $BB) and (Ord(S[3]) = $BF);
end;

// True when S holds nothing but an optional UTF-8 BOM and whitespace (spaces, tabs, CR, LF).
function IsBlankContent(const S: AnsiString): Boolean;
var
  I, Start: Integer;
begin
  Result := True;
  if HasUtf8Bom(S) then Start := 4 else Start := 1;
  for I := Start to Length(S) do
    if not ((Ord(S[I]) = 32) or (Ord(S[I]) = 9) or (Ord(S[I]) = 13) or (Ord(S[I]) = 10)) then
    begin
      Result := False;
      Exit;
    end;
end;

// UTF-16 files (BOM FF FE or FE FF) can't be edited byte-wise; callers leave them alone.
function HasUtf16Bom(const S: AnsiString): Boolean;
begin
  Result := (Length(S) >= 2) and
    (((Ord(S[1]) = $FF) and (Ord(S[2]) = $FE)) or ((Ord(S[1]) = $FE) and (Ord(S[2]) = $FF)));
end;

function IsAsciiBytes(const S: AnsiString): Boolean;
var
  I: Integer;
begin
  Result := True;
  for I := 1 to Length(S) do
    if Ord(S[I]) > 127 then
    begin
      Result := False;
      Exit;
    end;
end;

// True when the line (with or without its line break) ends with the marker.
// Trailing spaces, tabs, CR and LF are ignored.
function LineHasMarker(const Line: AnsiString): Boolean;
var
  Marker: AnsiString;
  N, M, I: Integer;
begin
  Marker := HookMarker;
  N := Length(Line);
  while (N > 0) and ((Ord(Line[N]) = 13) or (Ord(Line[N]) = 10) or (Ord(Line[N]) = 32) or (Ord(Line[N]) = 9)) do
    N := N - 1;
  M := Length(Marker);
  Result := N >= M;
  if Result then
    for I := 1 to M do
      if Ord(Line[N - M + I]) <> Ord(Marker[I]) then
      begin
        Result := False;
        Exit;
      end;
end;

// True when the line dot-sources exactly "HookScript" (case-insensitive). The line is decoded
// as UTF-8, which is how the installer writes it.
function LineSourcesScript(const Line: AnsiString; const HookScript: String): Boolean;
begin
  try
    Result := Pos('"' + AnsiLowerCase(HookScript) + '"', AnsiLowerCase(Utf8Decode(Line))) > 0;
  except
    Result := False;
  end;
end;

// Copies Content into Kept without the marked lines. With OnlyScript set, only marked lines
// that dot-source that script are dropped. A UTF-8 BOM always stays, even when the first line
// goes. Returns how many lines were dropped.
function DropMarkedLines(const Content: AnsiString; const OnlyScript: String; var Kept: AnsiString): Integer;
var
  Line: AnsiString;
  I, Start: Integer;
  Last: Boolean;
begin
  Result := 0;
  Kept := '';
  Line := '';
  Start := 1;
  if HasUtf8Bom(Content) then
  begin
    Kept := Utf8Bom;
    Start := 4;
  end;
  for I := Start to Length(Content) do
  begin
    Line := Line + Content[I];
    Last := I = Length(Content);
    if (Ord(Content[I]) = 10) or Last then
    begin
      if LineHasMarker(Line) and ((OnlyScript = '') or LineSourcesScript(Line, OnlyScript)) then
        Result := Result + 1
      else
        Kept := Kept + Line;
      Line := '';
    end;
  end;
end;

// The file's line break: CRLF unless its first line ends with a bare LF.
function DetectEol(const S: AnsiString): AnsiString;
var
  I: Integer;
begin
  Result := #13#10;
  for I := 1 to Length(S) do
    if Ord(S[I]) = 10 then
    begin
      if (I = 1) or (Ord(S[I - 1]) <> 13) then Result := #10;
      Exit;
    end;
end;

// Replaces every marked line in FileName with HookLine, creating the file and its folder if
// needed. A new or empty file gets a UTF-8 BOM so Windows PowerShell 5.1 reads non-ASCII paths
// right. An existing file keeps its BOM state, unless it is plain ASCII without a BOM and
// HookLine is not ASCII; then a BOM is added, which changes nothing about how the old text reads.
// UTF-16 files are left alone (HookSkippedUtf16).
function AddHookToFile(const FileName, HookLine: String): Integer;
var
  Content, Kept, Line, Eol: AnsiString;
  BodyLen: Integer;
begin
  Content := '';
  if FileExists(FileName) then
    if not LoadStringFromFile(FileName, Content) then
    begin
      Result := HookFailed;
      Exit;
    end;
  if HasUtf16Bom(Content) then
  begin
    Result := HookSkippedUtf16;
    Exit;
  end;
  DropMarkedLines(Content, '', Kept);
  Eol := DetectEol(Kept);
  Line := Utf8Encode(HookLine);
  if HasUtf8Bom(Kept) then BodyLen := Length(Kept) - 3 else BodyLen := Length(Kept);
  if (BodyLen > 0) and (Ord(Kept[Length(Kept)]) <> 10) then
    Kept := Kept + Eol;
  if not HasUtf8Bom(Kept) and IsAsciiBytes(Kept) and ((BodyLen = 0) or not IsAsciiBytes(Line)) then
    Kept := Utf8Bom + Kept;
  if ForceDirectories(ExtractFileDir(FileName)) and SaveStringToFile(FileName, Kept + Line + Eol, False) then
    Result := HookOk
  else
    Result := HookFailed;
end;

// Removes the marked lines that dot-source HookScript from FileName. Other marked lines (such as
// install.ps1's line pointing at a repo checkout) stay. A file with nothing to remove, and any
// UTF-16 file (HookSkippedUtf16), is left untouched. A file left with nothing but a BOM and
// whitespace is deleted, since the installer most likely created it; its folder stays.
function RemoveHookFromFile(const FileName, HookScript: String): Integer;
var
  Content, Kept: AnsiString;
begin
  Result := HookOk;
  if not FileExists(FileName) then Exit;
  if not LoadStringFromFile(FileName, Content) then
  begin
    Result := HookFailed;
    Exit;
  end;
  if HasUtf16Bom(Content) then
  begin
    Result := HookSkippedUtf16;
    Exit;
  end;
  if DropMarkedLines(Content, HookScript, Kept) = 0 then Exit;
  if IsBlankContent(Kept) then
  begin
    if not DeleteFile(FileName) then
      Result := HookFailed;
  end
  else if not SaveStringToFile(FileName, Kept, False) then
    Result := HookFailed;
end;

// The execution policy that one Group Policy key sets, or '' when it sets none. Enable is the
// EnableScripts value as text ('' when absent): 0 turns scripts off, 1 applies Policy.
function GpoPsPolicy(const Enable, Policy: String): String;
begin
  Result := '';
  if Enable = '0' then
    Result := 'Restricted'
  else if (Enable = '1') and (Policy <> '') then
    Result := Policy;
end;

// Windows PowerShell's effective execution policy for new sessions, from registry values in the
// order PowerShell applies them: machine Group Policy, user Group Policy, CurrentUser, then
// LocalMachine ('' for an absent value). Undefined passes on to the next scope; nothing set,
// or Default, means Restricted, the default on client Windows. Pure, so the tests can feed it.
function EffectivePsPolicy(const MachineGpoEnable, MachineGpoPolicy, UserGpoEnable, UserGpoPolicy,
  UserPolicy, MachinePolicy: String): String;
var
  Scopes: TArrayOfString;
  I: Integer;
begin
  SetArrayLength(Scopes, 4);
  Scopes[0] := GpoPsPolicy(MachineGpoEnable, MachineGpoPolicy);
  Scopes[1] := GpoPsPolicy(UserGpoEnable, UserGpoPolicy);
  Scopes[2] := UserPolicy;
  Scopes[3] := MachinePolicy;
  Result := 'Restricted';
  for I := 0 to 3 do
    if (Trim(Scopes[I]) <> '') and (CompareText(Trim(Scopes[I]), 'Undefined') <> 0) then
    begin
      Result := Trim(Scopes[I]);
      if CompareText(Result, 'Default') = 0 then
        Result := 'Restricted';
      Exit;
    end;
end;

// True when the policy lets an unsigned local profile script run. Restricted, AllSigned and
// anything unknown don't, so the profile is left alone rather than made to show an error.
function PsPolicyRunsProfiles(const Policy: String): Boolean;
begin
  Result := (CompareText(Policy, 'RemoteSigned') = 0) or (CompareText(Policy, 'Unrestricted') = 0) or
    (CompareText(Policy, 'Bypass') = 0);
end;

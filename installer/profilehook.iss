// Profile hook editing for the installer and its test harness.
// Works on the raw bytes of the profile so everything we don't touch stays exactly as it was:
// encoding, BOM, line endings and any non-UTF-8 text. Only lines ending with the marker are
// removed, and the new hook line is appended as UTF-8.

const
  HookMarker = '# warp-discord-presence';

// The UTF-8 byte order mark as a byte string.
function Utf8Bom: AnsiString;
begin
  Result := Utf8Encode(#$FEFF);
end;

function HasUtf8Bom(const S: AnsiString): Boolean;
begin
  Result := (Length(S) >= 3) and (Ord(S[1]) = $EF) and (Ord(S[2]) = $BB) and (Ord(S[3]) = $BF);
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

// Copies Content into Kept without the marked lines. Returns how many lines were dropped.
function DropMarkedLines(const Content: AnsiString; var Kept: AnsiString): Integer;
var
  Line: AnsiString;
  I: Integer;
begin
  Result := 0;
  Kept := '';
  Line := '';
  for I := 1 to Length(Content) do
  begin
    Line := Line + Content[I];
    if Ord(Content[I]) = 10 then
    begin
      if LineHasMarker(Line) then Result := Result + 1 else Kept := Kept + Line;
      Line := '';
    end;
  end;
  if Line <> '' then
    if LineHasMarker(Line) then Result := Result + 1 else Kept := Kept + Line;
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

// Replaces any marked lines in FileName with HookLine, creating the file and its folder if needed.
// A new or empty file gets a UTF-8 BOM so Windows PowerShell 5.1 reads non-ASCII paths right.
// An existing file keeps its BOM state, unless it is plain ASCII without a BOM and HookLine is
// not ASCII; then a BOM is added, which changes nothing about how the old text reads.
function AddHookToFile(const FileName, HookLine: String): Boolean;
var
  Content, Kept, Line, Eol: AnsiString;
  BodyLen: Integer;
begin
  Content := '';
  if FileExists(FileName) then
    if not LoadStringFromFile(FileName, Content) then
    begin
      Result := False;
      Exit;
    end;
  DropMarkedLines(Content, Kept);
  Eol := DetectEol(Kept);
  Line := Utf8Encode(HookLine);
  if HasUtf8Bom(Kept) then BodyLen := Length(Kept) - 3 else BodyLen := Length(Kept);
  if (BodyLen > 0) and (Ord(Kept[Length(Kept)]) <> 10) then
    Kept := Kept + Eol;
  if not HasUtf8Bom(Kept) and IsAsciiBytes(Kept) and ((BodyLen = 0) or not IsAsciiBytes(Line)) then
    Kept := Utf8Bom + Kept;
  Result := ForceDirectories(ExtractFileDir(FileName)) and SaveStringToFile(FileName, Kept + Line + Eol, False);
end;

// Removes the marked lines from FileName. A file without any is left untouched.
function RemoveHookFromFile(const FileName: String): Boolean;
var
  Content, Kept: AnsiString;
begin
  Result := True;
  if not FileExists(FileName) then Exit;
  if not LoadStringFromFile(FileName, Content) then
  begin
    Result := False;
    Exit;
  end;
  if DropMarkedLines(Content, Kept) > 0 then
    Result := SaveStringToFile(FileName, Kept, False);
end;

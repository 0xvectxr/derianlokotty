; Inno Setup 6 script for derianlokotty
; Builds a Windows Setup Wizard with:
;   - derianlokotty.exe + lokote.exe + README.md
;   - Optional sideloaded conpty.dll / OpenConsole.exe (if present in target/release)
;   - PATH registration & automatic removal on uninstall
;   - Start Menu & optional Desktop shortcuts
;   - Optional "Open derianlokotty here" Explorer context menu
;   - Full Add/Remove Programs uninstaller (with optional config cleanup)

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

#ifndef ReleaseDir
  #define ReleaseDir "..\target\release"
#endif

#ifndef OutputDir
  #define OutputDir "..\dist"
#endif

#define AppName "derianlokotty"
#define AppPublisher "derianlokotty"
#define AppExeName "derianlokotty.exe"
#define CliExeName "lokote.exe"

[Setup]
AppId={{8F3B4D2E-7C6A-4E91-9A55-D3E1A4C0B721}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutputDir}
OutputBaseFilename=derianlokotty-setup-{#AppVersion}-x64
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
SetupIconFile=..\derianlokotty.ico
ChangesEnvironment=yes
UninstallDisplayIcon={app}\{#AppExeName}
UninstallDisplayName={#AppName}
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "addtopath"; Description: "Add {#AppName} and lokote to PATH"; GroupDescription: "System integration:"
Name: "contextmenu"; Description: "Add ""Open {#AppName} here"" to Explorer context menu"; GroupDescription: "System integration:"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#ReleaseDir}\{#AppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#ReleaseDir}\{#CliExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
; Optional sideloaded APC-capable ConPTY binaries (bundled automatically if present)
Source: "{#ReleaseDir}\conpty.dll"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "{#ReleaseDir}\OpenConsole.exe"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExeName}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; Tasks: desktopicon

[Registry]
; Explorer folder background context menu
Root: HKA; Subkey: "Software\Classes\Directory\Background\shell\derianlokotty"; ValueType: string; ValueName: ""; ValueData: "Open derianlokotty here"; Tasks: contextmenu; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Directory\Background\shell\derianlokotty"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\{#AppExeName}"",0"; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\Directory\Background\shell\derianlokotty\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExeName}"""; Tasks: contextmenu
; Explorer folder context menu
Root: HKA; Subkey: "Software\Classes\Directory\shell\derianlokotty"; ValueType: string; ValueName: ""; ValueData: "Open derianlokotty here"; Tasks: contextmenu; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Directory\shell\derianlokotty"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\{#AppExeName}"",0"; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\Directory\shell\derianlokotty\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExeName}"""; Tasks: contextmenu

[Run]
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(AppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[Code]
function GetEnvRootKey(): Integer;
begin
  if IsAdminInstallMode then
    Result := HKEY_LOCAL_MACHINE
  else
    Result := HKEY_CURRENT_USER;
end;

function GetEnvSubKey(): string;
begin
  if IsAdminInstallMode then
    Result := 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment'
  else
    Result := 'Environment';
end;

function NormalizePathEntry(const P: string): string;
begin
  Result := LowerCase(RemoveBackslashUnlessRoot(Trim(P)));
end;

function PathContains(const CurrentPath, Entry: string): Boolean;
var
  Parts, NormEntry: string;
  Semi: Integer;
  Item: string;
begin
  Result := False;
  NormEntry := NormalizePathEntry(Entry);
  Parts := CurrentPath;
  while Parts <> '' do
  begin
    Semi := Pos(';', Parts);
    if Semi > 0 then
    begin
      Item := Copy(Parts, 1, Semi - 1);
      Delete(Parts, 1, Semi);
    end
    else
    begin
      Item := Parts;
      Parts := '';
    end;
    if NormalizePathEntry(Item) = NormEntry then
    begin
      Result := True;
      Exit;
    end;
  end;
end;

procedure AddToPath(const Entry: string);
var
  RootKey: Integer;
  SubKey, CurrentPath, NewPath: string;
begin
  RootKey := GetEnvRootKey();
  SubKey := GetEnvSubKey();
  if not RegQueryStringValue(RootKey, SubKey, 'Path', CurrentPath) then
    CurrentPath := '';
  if PathContains(CurrentPath, Entry) then
    Exit;

  if (CurrentPath <> '') and (Copy(CurrentPath, Length(CurrentPath), 1) <> ';') then
    NewPath := CurrentPath + ';' + Entry
  else
    NewPath := CurrentPath + Entry;

  RegWriteExpandStringValue(RootKey, SubKey, 'Path', NewPath);
end;

procedure RemoveFromPath(const Entry: string);
var
  RootKey: Integer;
  SubKey, CurrentPath, NewPath, Item, NormEntry: string;
  Semi: Integer;
  Changed: Boolean;
begin
  RootKey := GetEnvRootKey();
  SubKey := GetEnvSubKey();
  if not RegQueryStringValue(RootKey, SubKey, 'Path', CurrentPath) then
    Exit;

  NormEntry := NormalizePathEntry(Entry);
  NewPath := '';
  Changed := False;

  while CurrentPath <> '' do
  begin
    Semi := Pos(';', CurrentPath);
    if Semi > 0 then
    begin
      Item := Copy(CurrentPath, 1, Semi - 1);
      Delete(CurrentPath, 1, Semi);
    end
    else
    begin
      Item := CurrentPath;
      CurrentPath := '';
    end;

    if NormalizePathEntry(Item) = NormEntry then
      Changed := True
    else if Item <> '' then
    begin
      if NewPath <> '' then
        NewPath := NewPath + ';' + Item
      else
        NewPath := Item;
    end;
  end;

  if Changed then
  begin
    RegWriteExpandStringValue(RootKey, SubKey, 'Path', NewPath);
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('addtopath') then
  begin
    AddToPath(ExpandConstant('{app}'));
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  ConfigDir: string;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    RemoveFromPath(ExpandConstant('{app}'));
    if not UninstallSilent then
    begin
      ConfigDir := ExpandConstant('{%USERPROFILE}\.config\derianlokotty');
      if DirExists(ConfigDir) then
      begin
        if MsgBox(
          'Do you also want to remove your derianlokotty configuration files?'#13#10 + ConfigDir,
          mbConfirmation,
          MB_YESNO or MB_DEFBUTTON2
        ) = IDYES then
        begin
          DelTree(ConfigDir, True, True, True);
        end;
      end;
    end;
  end;
end;

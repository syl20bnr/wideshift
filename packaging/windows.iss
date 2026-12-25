; Compile with /DAppVersion=<version> after building the app in release mode.
#define Exe "WideShift.exe"

[Setup]
AppId=com.syl20bnr.wideshift
AppName=WideShift
AppVersion={#AppVersion}
AppPublisher=Sylvain Benner
AppPublisherURL=https://github.com/syl20bnr/wideshift
; The mutex of a running WideShift, see instance.rs.
AppMutex=Local\syl20bnr.wideshift
; Windows 11
MinVersion=10.0.22000
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
DefaultDirName={autopf}\WideShift
DisableProgramGroupPage=yes
SetupIconFile=..\crates\wideshift\assets\app.ico
UninstallDisplayName=WideShift
UninstallDisplayIcon={app}\{#Exe}
OutputDir=..\dist
OutputBaseFilename=WideShift-windows-x86_64-setup
#ifdef Sign
SignTool=Signer
SignedUninstaller=yes
#endif

[Files]
#ifdef Sign
Source: "..\dist\{#Exe}"; DestDir: "{app}"; Flags: ignoreversion sign
#else
Source: "..\dist\{#Exe}"; DestDir: "{app}"; Flags: ignoreversion
#endif
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\WideShift"; Filename: "{app}\{#Exe}"

[Run]
Filename: "{app}\{#Exe}"; Description: "{cm:LaunchProgram,WideShift}"; Flags: nowait postinstall skipifsilent

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';

{ Without WideShift nothing brings the resolution and the taskbar back. }
function InitializeUninstall(): Boolean;
var
  Mode: AnsiString;
begin
  Result := not LoadStringFromFile(ExpandConstant('{userappdata}\WideShift\mode-state.ron'), Mode)
    or (Pos('active:true', String(Mode)) = 0);
  if not Result then
    SuppressibleMsgBox('WideShift is in Gaming Mode. Choose Return to Desktop first, then uninstall it.',
      mbError, MB_OK, IDOK);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Command: String;
begin
  { A portable copy can take ownership of the same per-user startup entry. }
  if (CurUninstallStep = usPostUninstall) and
     RegQueryStringValue(HKCU, RunKey, 'WideShift', Command) and
     (Pos(Lowercase(ExpandConstant('"{app}\{#Exe}"')), Lowercase(Command)) = 1) then
    RegDeleteValue(HKCU, RunKey, 'WideShift');
end;

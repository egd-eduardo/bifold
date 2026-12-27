; Installs Bifold for the current user. Run through scripts/package-windows.ps1.
[Setup]
AppId={{6D0C0E57-7B0E-4E0B-9C39-0B1F01DB1F01}
AppName=Bifold
AppVersion={#Version}
AppPublisher=Eduardo Dias
AppPublisherURL=https://github.com/egd-eduardo/bifold
DefaultDirName={autopf}\Bifold
DefaultGroupName=Bifold
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
#if Arch == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#else
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif
MinVersion=10.0.17763
SourceDir=..
OutputDir=dist
OutputBaseFilename=Bifold-{#Version}-windows-{#Arch}-setup
SetupIconFile=windows\assets\bifold.ico
UninstallDisplayIcon={app}\Bifold.exe
LicenseFile=LICENSE
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
[Tasks]
Name: desktop; Description: "Create a &desktop shortcut"; Flags: unchecked
[Files]
Source: "dist\{#Arch}\*"; DestDir: "{app}"; Flags: ignoreversion
[Icons]
Name: "{autoprograms}\Bifold"; Filename: "{app}\Bifold.exe"
Name: "{autodesktop}\Bifold"; Filename: "{app}\Bifold.exe"; Tasks: desktop
[Run]
Filename: "{app}\Bifold.exe"; Description: "Start Bifold"; Flags: nowait postinstall skipifsilent
; When Bifold updates itself, it opens again.
Filename: "{app}\Bifold.exe"; Flags: nowait; Check: Reopen
[Code]
function OpenProcess(Access: DWORD; Inherit: BOOL; Id: DWORD): THandle; external 'OpenProcess@kernel32.dll stdcall';
function WaitForSingleObject(Process: THandle; Milliseconds: DWORD): DWORD; external 'WaitForSingleObject@kernel32.dll stdcall';
function CloseHandle(Process: THandle): BOOL; external 'CloseHandle@kernel32.dll stdcall';

function Reopen: Boolean;
begin
  Result := ExpandConstant('{param:reopen|0}') = '1';
end;
{ Bifold starts this while it is still open; it saves its settings as it closes. }
function InitializeSetup: Boolean;
var
  Id: Longint;
  Process: THandle;
begin
  Id := StrToIntDef(ExpandConstant('{param:waitfor|0}'), 0);
  if Id <> 0 then begin
    Process := OpenProcess($100000, False, Id);
    if Process <> 0 then begin
      WaitForSingleObject(Process, 60000);
      CloseHandle(Process);
    end;
  end;
  Result := True;
end;

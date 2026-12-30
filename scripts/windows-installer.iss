#ifndef AppVersion
  #error AppVersion must be provided by package-windows.ps1
#endif

[Setup]
AppId={{604C3403-A48A-467A-9A9F-2CE4A4651E40}
AppName=Hanasu
AppVersion={#AppVersion}
AppPublisher=MantakaMahir
AppPublisherURL=https://hanasu.gotiq.co/
AppSupportURL=https://github.com/MantakaMahir/hanasu/issues
DefaultDirName={localappdata}\Programs\Hanasu
DefaultGroupName=Hanasu
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0
AppMutex=Local\DesktopDictation-e4d221c7
UninstallDisplayIcon={app}\Hanasu.exe
SetupIconFile=..\assets\hanasu.ico
OutputDir=..\target\packages
OutputBaseFilename=Hanasu-Windows-x64-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Files]
Source: "..\target\release\hanasu-dictation.exe"; DestDir: "{app}"; DestName: "Hanasu.exe"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\NOTICE.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\ui\fonts\*-OFL.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\target\windows-installer\MicrosoftEdgeWebview2Setup.exe"; Flags: dontcopy

[Icons]
Name: "{userprograms}\Hanasu"; Filename: "{app}\Hanasu.exe"; WorkingDir: "{app}"

[Registry]
; Hanasu adds this itself for Launch at login. Setup only removes it on uninstall.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Hanasu"; Flags: dontcreatekey uninsdeletevalue

[Run]
Filename: "{app}\Hanasu.exe"; Description: "Launch Hanasu"; Flags: postinstall nowait skipifsilent

[Code]
const
  WebView2Key = 'SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';
  WebView2Setup = 'MicrosoftEdgeWebview2Setup.exe';

function RuntimeInstalled(RootKey: Integer): Boolean;
var
  Version: String;
begin
  Result := RegQueryStringValue(RootKey, WebView2Key, 'pv', Version) and
    (Version <> '') and (Version <> '0.0.0.0');
end;

function HasWebView2: Boolean;
begin
  Result := RuntimeInstalled(HKLM32) or RuntimeInstalled(HKCU);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ExitCode: Integer;
begin
  Result := '';
  if HasWebView2 then begin
    Log('Microsoft Edge WebView2 Runtime is already installed.');
    exit;
  end;

  ExtractTemporaryFile(WebView2Setup);
  if Exec(ExpandConstant('{tmp}\') + WebView2Setup, '/silent /install', '',
          SW_HIDE, ewWaitUntilTerminated, ExitCode) then begin
    Log('Microsoft Edge WebView2 Runtime setup exit code: ' + IntToStr(ExitCode));
    if HasWebView2 then exit;
    if ExitCode = 3010 then begin
      NeedsRestart := True;
      Result := 'Restart Windows to finish installing WebView2, then run Hanasu Setup again.';
      exit;
    end;
  end;
  Result := 'Hanasu needs Microsoft Edge WebView2 Runtime. Check your internet connection, ' +
    'or install the runtime from https://developer.microsoft.com/microsoft-edge/webview2/ and run Setup again.';
end;

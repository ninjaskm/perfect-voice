; Perfect Voice installer (Inno Setup 6).
; Built by scripts/build-installer.ps1 locally and by CI on a version
; tag. The exe inside is always built by CI or from a clean checkout,
; never taken from the author's PC: his local build embeds a personal
; music model that must not be distributed.
;
; Slice 1: per-user install, shortcuts, uninstaller and VB-CABLE
; detection page. Downloading VB-CABLE from the official VB-Audio
; source inside this installer is the next slice (PENDENCIAS P6.1);
; the VB-CABLE binary is never bundled (CONTEXTO.md section 4).

#ifndef AppVersion
  #error AppVersion must be passed by the build script, e.g. iscc /DAppVersion=0.002
#endif

[Setup]
AppId={{791CBA14-5C5A-4F89-9583-BBC114949352}
AppName=Perfect Voice
AppVersion={#AppVersion}
AppPublisher=Matheus Cavalcanti Campos
AppPublisherURL=https://github.com/ninjaskm/perfect-voice
AppSupportURL=https://github.com/ninjaskm/perfect-voice/issues
AppUpdatesURL=https://github.com/ninjaskm/perfect-voice/releases
DefaultDirName={localappdata}\Programs\Perfect Voice
DefaultGroupName=Perfect Voice
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile=..\LICENSE
OutputDir=..\dist
OutputBaseFilename=PerfectVoice-Setup-{#AppVersion}
SetupIconFile=..\assets\perfect-voice.ico
UninstallDisplayIcon={app}\perfect-voice.exe
UninstallDisplayName=Perfect Voice
AppMutex=Local\PerfectVoice.SingleInstance.v1
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Shortcuts:"

[Files]
Source: "..\target\release\perfect-voice.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Perfect Voice"; Filename: "{app}\perfect-voice.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\Perfect Voice"; Filename: "{app}\perfect-voice.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\perfect-voice.exe"; Description: "Launch Perfect Voice"; Flags: nowait postinstall skipifsilent

[Code]
// VB-CABLE creates two audio endpoints: CABLE Input (render) and
// CABLE Output (capture). Their names live in the MMDevices registry
// keys, in the device description / friendly name properties.
function EndpointPresent(const SubKey, Needle: String): Boolean;
var
  Names: TArrayOfString;
  I: Integer;
  Value: String;
begin
  Result := False;
  if RegGetSubkeyNames(HKLM, SubKey, Names) then
  begin
    for I := 0 to GetArrayLength(Names) - 1 do
    begin
      if RegQueryStringValue(HKLM,
           SubKey + '\' + Names[I] + '\Properties',
           '{a45c254e-df1c-4efd-8020-67d146a850e0},2', Value) then
        if Pos(Needle, Value) > 0 then
        begin
          Result := True;
          Exit;
        end;
      if RegQueryStringValue(HKLM,
           SubKey + '\' + Names[I] + '\Properties',
           '{a45c254e-df1c-4efd-8020-67d146a850e0},14', Value) then
        if Pos(Needle, Value) > 0 then
        begin
          Result := True;
          Exit;
        end;
    end;
  end;
end;

function CablePresent: Boolean;
begin
  Result :=
    EndpointPresent(
      'SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render',
      'CABLE Input') and
    EndpointPresent(
      'SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Capture',
      'CABLE Output');
end;

procedure InitializeWizard;
var
  Page: TWizardPage;
  LabelText: TNewStaticText;
begin
  Page := CreateCustomPage(wpWelcome, 'VB-CABLE check',
    'Perfect Voice sends your processed voice through VB-CABLE by VB-Audio.');
  LabelText := TNewStaticText.Create(Page);
  LabelText.Parent := Page.Surface;
  LabelText.Left := 0;
  LabelText.Top := 0;
  LabelText.Width := Page.SurfaceWidth;
  LabelText.Height := ScaleY(160);
  LabelText.AutoSize := False;
  LabelText.WordWrap := True;
  if CablePresent then
    LabelText.Caption :=
      'VB-CABLE detected on this PC.' + #13#10#13#10 +
      'Perfect Voice will keep your existing VB-CABLE install exactly ' +
      'as it is. After installing, pick CABLE Output as the microphone ' +
      'in Discord or your game.'
  else
    LabelText.Caption :=
      'VB-CABLE was not detected on this PC.' + #13#10#13#10 +
      'Perfect Voice needs VB-CABLE (free, by VB-Audio) to create the ' +
      'virtual microphone other apps hear. Perfect Voice will still ' +
      'install now, but the virtual microphone stays unavailable until ' +
      'VB-CABLE is installed from the official source ' +
      '(vb-audio.com/Cable) and Windows is restarted.';
end;

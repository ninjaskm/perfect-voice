; Perfect Voice installer (Inno Setup 6).
; Built by scripts/build-installer.ps1 locally and by CI on a version
; tag. The exe inside is always built by CI or from a clean checkout,
; never taken from the author's PC: his local build embeds a personal
; music model that must not be distributed.
;
; Per-user install, shortcuts, uninstaller and the VB-CABLE flow
; (PENDENCIAS P6.1): detect CABLE Input/Output; when missing (or when
; the user picks reinstall), download the official VB-Audio driver
; pack, verify its SHA-256, extract it and open the official VB-CABLE
; setup visibly as administrator. The VB-CABLE binary is never bundled
; (CONTEXTO.md section 4). After a VB-CABLE install the wizard asks
; for the Windows restart VB-Audio requires, and Perfect Voice opens
; by itself exactly once after that restart (RunOnce).

#ifndef AppVersion
  #error AppVersion must be passed by the build script, e.g. iscc /DAppVersion=0.003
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
const
  // Official VB-Audio source, linked from https://vb-audio.com/Cable/
  // Pack 46 is the current Windows package. The SHA-256 below was
  // measured on the file served by that URL on 2026-12-29; if
  // VB-Audio ever replaces the pack, the hash check fails closed
  // (download deleted, nothing runs) instead of running unverified
  // bytes, and the user is pointed at the official page.
  CableUrl =
    'https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack46.zip';
  CableFile = 'VBCABLE_Driver_Pack46.zip';
  CableSha256 =
    'bc44e8974191a5a2427d6c979e2dab08dbb09925f3f435dfa2f0ba3e45b6eb90';
  CablePageUrl = 'https://vb-audio.com/Cable/';

var
  CablePage: TWizardPage;
  DownloadPage: TDownloadWizardPage;
  ChoiceKeep: TNewRadioButton;
  ChoiceInstall: TNewRadioButton;
  CablePresentAtStart: Boolean;
  CableInstalledNow: Boolean;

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

function OnDownloadProgress(const Url, FileName: String;
  const Progress, ProgressMax: Int64): Boolean;
begin
  if Progress = ProgressMax then
    Log(Format('VB-CABLE pack downloaded: %s', [FileName]));
  Result := True;
end;

// One attempt: download (hash-verified by Inno), extract, then open
// the official VB-CABLE setup visibly, elevated. Returns '' on
// success or a plain-English error the user can act on.
function TryInstallCable: String;
var
  ZipPath, ExtractDir, Params: String;
  ResultCode: Integer;
begin
  Result := '';
  ZipPath := ExpandConstant('{tmp}\') + CableFile;
  ExtractDir := ExpandConstant('{tmp}\perfect-voice-vbcable');

  DownloadPage.Clear;
  DownloadPage.Add(CableUrl, CableFile, CableSha256);
  DownloadPage.Show;
  try
    try
      DownloadPage.Download;
    except
      // Covers no internet, a failed transfer and a SHA-256
      // mismatch alike: whatever arrived is deleted, never run.
      DeleteFile(ZipPath);
      Result :=
        'The VB-CABLE download from the official VB-Audio source ' +
        'did not finish or did not pass its SHA-256 check, so ' +
        'nothing was run. Check your internet connection and ' +
        'retry, or download VB-CABLE yourself from ' + CablePageUrl;
      Exit;
    end;
  finally
    DownloadPage.Hide;
  end;

  Params := '-NoProfile -ExecutionPolicy Bypass -Command ' +
    '"Expand-Archive -LiteralPath ''' + ZipPath +
    ''' -DestinationPath ''' + ExtractDir + ''' -Force"';
  if (not Exec('powershell.exe', Params, '', SW_HIDE,
        ewWaitUntilTerminated, ResultCode)) or (ResultCode <> 0) then
  begin
    Result :=
      'The downloaded VB-CABLE pack could not be extracted. ' +
      'Retry, or download VB-CABLE yourself from ' + CablePageUrl;
    Exit;
  end;

  if not FileExists(ExtractDir + '\VBCABLE_Setup_x64.exe') then
  begin
    Result :=
      'The official VB-CABLE pack did not contain ' +
      'VBCABLE_Setup_x64.exe, so nothing was run. Download ' +
      'VB-CABLE yourself from ' + CablePageUrl;
    Exit;
  end;

  // The official setup window, as administrator: the user clicks
  // "Install Driver" there. Perfect Voice never installs the driver
  // silently behind VB-Audio's back.
  if not ShellExec('runas', ExtractDir + '\VBCABLE_Setup_x64.exe',
       '', ExtractDir, SW_SHOW, ewWaitUntilTerminated, ResultCode) then
  begin
    Result :=
      'The official VB-CABLE setup did not open (administrator ' +
      'permission is required to install a driver). Retry and ' +
      'accept the Windows prompt, or download VB-CABLE yourself ' +
      'from ' + CablePageUrl;
    Exit;
  end;

  CableInstalledNow := True;
end;

// Retry until it works or the user chooses to continue without
// VB-CABLE. Perfect Voice still installs either way; without the
// cable the virtual microphone stays unavailable and the app says
// so on its panel.
function InstallCableWithRetry: Boolean;
var
  ErrorText: String;
begin
  Result := True;
  while True do
  begin
    ErrorText := TryInstallCable;
    if ErrorText = '' then
      Exit;
    if MsgBox(ErrorText + #13#10#13#10 +
         'Retry the VB-CABLE download and setup now? ' +
         'Choosing Cancel continues installing Perfect Voice ' +
         'without VB-CABLE; you can install VB-CABLE later ' +
         'from the official page above.',
         mbError, MB_RETRYCANCEL) <> IDRETRY then
      Exit;
  end;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if (CurPageID = CablePage.ID) and ChoiceInstall.Checked and
     (not WizardSilent) then
    Result := InstallCableWithRetry;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  // After the VB-CABLE restart, open Perfect Voice by itself
  // exactly once so the user lands on the panel and can pick the
  // real microphone and test. RunOnce deletes itself after firing.
  if (CurStep = ssPostInstall) and CableInstalledNow then
    RegWriteStringValue(HKCU,
      'Software\Microsoft\Windows\CurrentVersion\RunOnce',
      'PerfectVoiceFirstSetup',
      '"' + ExpandConstant('{app}\perfect-voice.exe') + '"');
end;

function RestartNeeded: Boolean;
begin
  // VB-Audio requires a Windows restart after installing the
  // driver; the wizard offers it at the end, and RunOnce above
  // still fires if the user restarts later.
  Result := CableInstalledNow;
end;

procedure InitializeWizard;
var
  LabelText: TNewStaticText;
begin
  CablePresentAtStart := CablePresent;
  CableInstalledNow := False;

  CablePage := CreateCustomPage(wpWelcome, 'VB-CABLE check',
    'Perfect Voice sends your processed voice through VB-CABLE by VB-Audio.');

  LabelText := TNewStaticText.Create(CablePage);
  LabelText.Parent := CablePage.Surface;
  LabelText.Left := 0;
  LabelText.Top := 0;
  LabelText.Width := CablePage.SurfaceWidth;
  LabelText.Height := ScaleY(150);
  LabelText.AutoSize := False;
  LabelText.WordWrap := True;

  ChoiceKeep := TNewRadioButton.Create(CablePage);
  ChoiceKeep.Parent := CablePage.Surface;
  ChoiceKeep.Left := 0;
  ChoiceKeep.Top := ScaleY(160);
  ChoiceKeep.Width := CablePage.SurfaceWidth;
  ChoiceKeep.Height := ScaleY(28);

  ChoiceInstall := TNewRadioButton.Create(CablePage);
  ChoiceInstall.Parent := CablePage.Surface;
  ChoiceInstall.Left := 0;
  ChoiceInstall.Top := ScaleY(192);
  ChoiceInstall.Width := CablePage.SurfaceWidth;
  ChoiceInstall.Height := ScaleY(28);

  if CablePresentAtStart then
  begin
    LabelText.Caption :=
      'VB-CABLE detected on this PC.' + #13#10#13#10 +
      'Perfect Voice will keep your existing VB-CABLE install ' +
      'exactly as it is. After installing, pick CABLE Output as ' +
      'the microphone in Discord or your game.' + #13#10#13#10 +
      'VB-CABLE is donationware by VB-Audio (vb-audio.com/Cable). ' +
      'If it helps you, consider donating to them.';
    ChoiceKeep.Caption := 'Keep my existing VB-CABLE (recommended)';
    ChoiceKeep.Checked := True;
    ChoiceInstall.Caption :=
      'Download and reinstall VB-CABLE from VB-Audio anyway';
  end
  else
  begin
    LabelText.Caption :=
      'VB-CABLE was not detected on this PC.' + #13#10#13#10 +
      'Perfect Voice needs VB-CABLE, by VB-Audio, to create the ' +
      'virtual microphone other apps hear. This installer can ' +
      'download it from the official VB-Audio source, verify it, ' +
      'and open the official VB-CABLE setup for you. Windows ' +
      'will ask for administrator permission, and a restart is ' +
      'required afterwards; Perfect Voice opens by itself once ' +
      'after that restart.' + #13#10#13#10 +
      'VB-CABLE is donationware by VB-Audio (vb-audio.com/Cable). ' +
      'If it helps you, consider donating to them.';
    ChoiceInstall.Caption :=
      'Download and install VB-CABLE now (recommended)';
    ChoiceInstall.Checked := True;
    ChoiceKeep.Caption :=
      'Skip for now (the virtual microphone stays unavailable)';
  end;

  DownloadPage := CreateDownloadPage(
    'Downloading VB-CABLE',
    'Downloading the official VB-CABLE driver pack from VB-Audio...',
    @OnDownloadProgress);
end;

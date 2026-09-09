; pressandhold — Inno Setup script
;
; Built by .github/workflows/release.yml on a Windows runner:
;   ISCC.exe /DAppVersion=0.1.0-beta.3 installer\pressandhold.iss
;
; ---------------------------------------------------------------------------
; Why this installs per-user and never asks for administrator
; ---------------------------------------------------------------------------
;
; The daemon refuses to run elevated (see SECURITY.md): an elevated keyboard
; hook can read and inject into elevated windows, including credential prompts.
;
; A conventional "install into Program Files" wizard runs elevated, and any
; process it launches inherits that elevation — so the tick-box at the end of
; setup would start the app as administrator and the app would immediately
; refuse to run. The user would see an installer that appears to work and a
; program that will not start.
;
; Installing per-user solves that at the root rather than papering over it:
; setup runs unelevated, so the program it launches is unelevated too. It also
; means no UAC prompt at all, which for a keyboard hook is the honest ask —
; this software genuinely does not need administrator rights, and should not
; be in the habit of requesting them.
;
; Consequence to keep in mind when editing: everything here must stay writable
; by a normal user. No HKLM, no Program Files, no services.

#ifndef AppVersion
  #define AppVersion "0.0.0-dev"
#endif

#define AppName      "pressandhold"
#define AppPublisher "The pressandhold contributors"
#define AppExe       "pressandhold.exe"
#define CliExe       "pah.exe"
#define AppUrl       "https://pressandhold.anthonyacevedo.dev/"

[Setup]
AppId={{9E4D2A31-6C5B-4F0E-9A77-2B1D8C3F5E60}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppUrl}
AppSupportURL=https://github.com/TXOTY/pressandhold/issues
AppUpdatesURL=https://github.com/TXOTY/pressandhold/releases
; Must be numeric x.x.x.x — the pre-release suffix lives in AppVersion.
VersionInfoVersion=0.1.0
VersionInfoDescription=Hold a key for accents on Windows

; The whole point — see the header comment.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog

; With PrivilegesRequired=lowest these resolve under the user's profile:
;   {autopf}      -> %LOCALAPPDATA%\Programs
;   {autoprograms}-> the user's own Start menu
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
DisableDirPage=auto
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName} {#AppVersion}

ArchitecturesAllowed=x64
ArchitecturesInstallIn64BitMode=x64
MinVersion=10.0

OutputDir=..\dist
OutputBaseFilename=pressandhold-setup-{#AppVersion}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
LicenseFile=..\LICENSE-MIT
InfoBeforeFile=before-install.txt

; The daemon holds this mutex while running (app.rs, claim_single_instance).
; Inno checks it and offers to close the app rather than failing halfway
; through with "file in use".
AppMutex=Local\pressandhold-singleton
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "autostart"; \
  Description: "Start {#AppName} when I sign in"; \
  GroupDescription: "After installing:"
Name: "addtopath"; \
  Description: "Add the ""pah"" command to my PATH"; \
  GroupDescription: "After installing:"; \
  Flags: unchecked
Name: "desktopicon"; \
  Description: "Create a desktop shortcut"; \
  GroupDescription: "After installing:"; \
  Flags: unchecked

[Files]
Source: "..\dist\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\{#CliExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\SECURITY.md";    DestDir: "{app}"; Flags: ignoreversion
Source: "..\CHANGELOG.md";   DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE-MIT";    DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{group}\What this program can see (SECURITY)"; Filename: "{app}\SECURITY.md"
Name: "{group}\Uninstall {#AppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Registry]
; Same key and value name the app itself writes (autostart.rs), so the tray's
; "Start with Windows" tick and this installer task are one setting rather than
; two that disagree. uninsdeletevalue matters: a Run entry pointing at a deleted
; executable would have Windows trying to launch nothing on every sign-in.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; \
  ValueType: string; ValueName: "{#AppName}"; ValueData: """{app}\{#AppExe}"""; \
  Flags: uninsdeletevalue; Tasks: autostart

; PATH is per-user (HKCU\Environment), so no elevation and no risk to the
; machine-wide value. The Check keeps a repeat install from appending twice.
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; \
  ValueData: "{olddata};{app}"; \
  Check: NeedsAddPath(ExpandConstant('{app}')); Tasks: addtopath

[Run]
; No `runascurrentuser` gymnastics needed: setup is not elevated, so neither is
; this. That is the payoff of the per-user decision.
Filename: "{app}\{#AppExe}"; \
  Description: "Start {#AppName} now"; \
  Flags: nowait postinstall skipifsilent

[UninstallRun]
; Stop the daemon before removing its files. `taskkill` is in every supported
; Windows; the mutex check above handles the interactive case, this handles
; silent uninstalls.
Filename: "{sys}\taskkill.exe"; Parameters: "/IM {#AppExe} /F"; \
  Flags: runhidden skipifdoesntexist; RunOnceId: "StopDaemon"

[Code]
{ True when {app} is not already on the user's PATH. Without this, installing
  twice leaves the directory in PATH twice. }
function NeedsAddPath(Dir: string): Boolean;
var
  Existing: string;
begin
  if not RegQueryStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', Existing) then
  begin
    Result := True;
    exit;
  end;
  Result := Pos(';' + Lowercase(Dir) + ';', ';' + Lowercase(Existing) + ';') = 0;
end;

{ Settings live in %APPDATA%\pressandhold and are deliberately left behind on
  uninstall — someone reinstalling should not silently lose their bindings.
  Ask, rather than deciding for them. }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  ConfigDir: string;
begin
  { Never ask during a silent uninstall — an unattended run must not sit
    waiting on a dialog nobody can see. Silent means keep the settings. }
  if (CurUninstallStep = usPostUninstall) and (not UninstallSilent) then
  begin
    ConfigDir := ExpandConstant('{userappdata}\pressandhold');
    if DirExists(ConfigDir) then
    begin
      if MsgBox('Also delete your settings and key bindings?' + #13#10 + #13#10 +
                ConfigDir + #13#10 + #13#10 +
                'Choose No if you might reinstall — your bindings and their ' +
                'saved history will be waiting for you.',
                mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
        DelTree(ConfigDir, True, True, True);
    end;
  end;
end;

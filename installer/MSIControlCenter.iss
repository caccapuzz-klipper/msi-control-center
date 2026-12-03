#define MyAppName "MSI Control Center"
#define MyAppVersion "0.1.0"
#define MyAppPublisher "Marco"
#define MyAppExeName "msi-control-gui.exe"

[Setup]
AppId={{8D4F9B32-7C64-4C9A-9D5E-1A2B3C4D5E6F}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
AllowNoIcons=yes
OutputDir=..\dist
OutputBaseFilename=MSI-Control-Center-Setup-v{#MyAppVersion}
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
AppMutex=Local\MSIControlCenter_SingleInstance
CloseApplications=yes
SetupIconFile=..\assets\app_icon.ico
UninstallDisplayIcon={app}\{#MyAppExeName}

[Languages]
Name: "italian"; MessagesFile: "compiler:Languages\Italian.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "installpawnio"; Description: "Installa driver PawnIO (consigliato per accesso EC sicuro su Windows 10/11 + HVCI)"; GroupDescription: "Dipendenze Hardware:"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "autostart"; Description: "Avvia automaticamente con Windows (Task Scheduler elevato, zero UAC)"; GroupDescription: "Avvio:"

[Files]
Source: "..\target_dist\release\msi-control-gui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target_dist\release\msi-control-cli.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "deps\LpcACPIEC.bin"; DestDir: "{app}\assets"; Flags: ignoreversion
Source: "deps\PawnIO_setup.exe"; DestDir: "{tmp}"; Flags: deleteafterinstall; Tasks: installpawnio

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{group}\{cm:UninstallProgram,{#MyAppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{tmp}\PawnIO_setup.exe"; Parameters: "-install -silent"; StatusMsg: "Installazione driver firmato PawnIO..."; Flags: runhidden waituntilterminated skipifdoesntexist; Tasks: installpawnio
Filename: "schtasks.exe"; Parameters: "/Create /TN ""MSIControlCenterAutostart"" /TR ""\""{app}\{#MyAppExeName}\"" --minimized"" /SC ONLOGON /RL HIGHEST /F"; Flags: runhidden waituntilterminated; Tasks: autostart
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "schtasks.exe"; Parameters: "/Delete /TN ""MSIControlCenterAutostart"" /F"; Flags: runhidden; RunOnceId: "RemoveAutostartTask"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  Exec('taskkill.exe', '/F /IM msi-control-gui.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Result := '';
end;

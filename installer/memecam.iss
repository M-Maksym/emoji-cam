; Inno Setup script for MemeCam (Windows x64).
; Built by scripts/package_windows.ps1, which stages files in dist\MemeCam\ first:
;   ISCC /DAppVersion=0.2.0 /DSourceDir=..\dist\MemeCam installer\memecam.iss

#ifndef AppVersion
  #define AppVersion "0.2.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\dist\MemeCam"
#endif

[Setup]
AppId={{8C1E5A2B-6F0D-4B8A-9A55-3D2F7E41C9B0}
AppName=MemeCam
AppVersion={#AppVersion}
AppPublisher=MemeCam
DefaultDirName={autopf}\MemeCam
DefaultGroupName=MemeCam
UninstallDisplayIcon={app}\MemeCam.exe
OutputDir=..\dist
OutputBaseFilename=MemeCam-Setup-x64
Compression=lzma2/max
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Admin rights are needed to register the DirectShow camera filter.
PrivilegesRequired=admin
WizardStyle=modern
SetupIconFile=..\packaging\windows\memecam.ico
; Refuse to install/uninstall while MemeCam runs (name of its single-instance mutex).
AppMutex=memecam-app-instance
MinVersion=10.0

[Languages]
Name: "ukrainian"; MessagesFile: "compiler:Languages\Ukrainian.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\MemeCam.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\memecam_cam.dll"; DestDir: "{app}"; Flags: ignoreversion restartreplace uninsrestartdelete
Source: "{#SourceDir}\*.dll"; Excludes: "memecam_cam.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\assets\*"; DestDir: "{app}\assets"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceDir}\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#SourceDir}\install_camera.bat"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\uninstall_camera.bat"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\MemeCam"; Filename: "{app}\MemeCam.exe"
Name: "{group}\{cm:UninstallProgram,MemeCam}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\MemeCam"; Filename: "{app}\MemeCam.exe"; Tasks: desktopicon

[Run]
; Register the DirectShow camera filter (needs admin, which Setup has).
Filename: "{sys}\regsvr32.exe"; Parameters: "/s ""{app}\memecam_cam.dll"""; Flags: runhidden waituntilterminated
Filename: "{app}\MemeCam.exe"; Description: "{cm:LaunchProgram,MemeCam}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{sys}\regsvr32.exe"; Parameters: "/u /s ""{app}\memecam_cam.dll"""; Flags: runhidden waituntilterminated; RunOnceId: "UnregisterCamera"

[Messages]
ukrainian.FinishedLabel=MemeCam встановлено.%n%nПерезапустіть браузер і виберіть камеру MemeCam у налаштуваннях Google Meet (або Zoom / Teams).
english.FinishedLabel=MemeCam is installed.%n%nRestart your browser and select the "MemeCam" camera in Google Meet (or Zoom / Teams) settings.

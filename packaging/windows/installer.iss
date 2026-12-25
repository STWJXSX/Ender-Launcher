; Instalador por usuario, sin administrador. Uso: iscc /DVersion=0.1.0 packaging\windows\installer.iss
#ifndef Version
  #define Version "0.1.0"
#endif
[Setup]
AppId={{6E1C0B52-3B1D-4C39-9E0B-7A5F2D8C41E6}
AppName=Ender Launcher
AppVersion={#Version}
DefaultDirName={localappdata}\Programs\Ender Launcher
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
DisableDirPage=auto
OutputDir=..\..\dist
OutputBaseFilename=ender-launcher-{#Version}-windows-x86_64-setup
SetupIconFile=..\icons\ender-launcher.ico
UninstallDisplayIcon={app}\ender-launcher.exe
Compression=lzma2/max
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
ChangesAssociations=yes
CloseApplications=yes
[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"
[Tasks]
Name: "desktop"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked
Name: "mrpack"; Description: "{cm:AssocFileExtension,Ender Launcher,.mrpack}"
[Files]
Source: "..\..\target\release\ender-launcher.exe"; DestDir: "{app}"; Flags: ignoreversion
[Icons]
Name: "{autoprograms}\Ender Launcher"; Filename: "{app}\ender-launcher.exe"
Name: "{autodesktop}\Ender Launcher"; Filename: "{app}\ender-launcher.exe"; Tasks: desktop
[Registry]
Root: HKCU; Subkey: "Software\Classes\ender"; ValueType: string; ValueData: "URL:Ender Launcher"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\ender"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\ender\shell\open\command"; ValueType: string; ValueData: """{app}\ender-launcher.exe"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\EnderLauncher.mrpack"; ValueType: string; ValueData: "Modpack"; Flags: uninsdeletekey; Tasks: mrpack
Root: HKCU; Subkey: "Software\Classes\EnderLauncher.mrpack\DefaultIcon"; ValueType: string; ValueData: "{app}\ender-launcher.exe,0"; Tasks: mrpack
Root: HKCU; Subkey: "Software\Classes\EnderLauncher.mrpack\shell\open\command"; ValueType: string; ValueData: """{app}\ender-launcher.exe"" ""%1"""; Tasks: mrpack
Root: HKCU; Subkey: "Software\Classes\.mrpack\OpenWithProgids"; ValueType: string; ValueName: "EnderLauncher.mrpack"; ValueData: ""; Flags: uninsdeletevalue; Tasks: mrpack
[Run]
Filename: "{app}\ender-launcher.exe"; Description: "{cm:LaunchProgram,Ender Launcher}"; Flags: nowait postinstall skipifsilent

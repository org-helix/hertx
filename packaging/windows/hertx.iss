; hertx installer for Windows (Inno Setup 6).
;
; Build hertx first, then from the repository root:
;   iscc packaging\windows\hertx.iss
; The installer lands in dist\hertx-windows-setup.exe.
;
; Installs for the current user by default: no administrator rights, no UAC prompt.
; IT staff can install for every user of the machine with:  hertx-windows-setup.exe /ALLUSERS
; Silent install:  hertx-windows-setup.exe /VERYSILENT /SUPPRESSMSGBOXES
;
; Adapted from netlix (org-helix/netlix, packaging/windows/netlix.iss).

#define AppName "hertx"
#define Exe "..\..\target\release\hertx.exe"
#ifndef AppVersion
  #define AppVersion GetStringFileInfo(Exe, "ProductVersion")
#endif

[Setup]
; Never change AppId: it is how Windows recognises hertx for updates and uninstall.
AppId={{0A04FC47-3E46-462A-9895-10CDC7298465}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Helix
AppPublisherURL=https://github.com/org-helix
AppSupportURL=https://github.com/org-helix/hertx/issues
AppUpdatesURL=https://github.com/org-helix/hertx/releases
VersionInfoVersion={#AppVersion}
VersionInfoProductName={#AppName}
VersionInfoDescription={#AppName} setup

DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
DisableDirPage=auto
DisableReadyPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0

ChangesAssociations=yes
CloseApplications=yes
UninstallDisplayIcon={app}\hertx.exe
UninstallDisplayName={#AppName}

WizardStyle=modern
SetupIconFile=..\..\assets\icon\hertx.ico
WizardImageFile=wizard-100.bmp,wizard-125.bmp,wizard-150.bmp,wizard-200.bmp
WizardSmallImageFile=wizard-small-100.bmp,wizard-small-125.bmp,wizard-small-150.bmp,wizard-small-200.bmp
ShowLanguageDialog=auto

OutputDir=..\..\dist
OutputBaseFilename=hertx-windows-setup
Compression=lzma2/max
SolidCompression=yes

[Languages]
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
fr.AssocDesc=Ouvrir les fichiers .hertx avec hertx
en.AssocDesc=Open .hertx files with hertx
fr.FileType=Projet hertx
en.FileType=hertx project

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "assoc"; Description: "{cm:AssocDesc}"

[Files]
Source: "{#Exe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\assets\fonts\OFL-*.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\hertx.exe"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\hertx.exe"; Tasks: desktopicon

[Registry]
; .hertx files open in hertx (HKA = current user, or the machine with /ALLUSERS).
Root: HKA; Subkey: "Software\Classes\.hertx"; ValueType: string; ValueName: ""; ValueData: "hertx.Project"; Flags: uninsdeletevalue uninsdeletekeyifempty; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.hertx\OpenWithProgids"; ValueType: string; ValueName: "hertx.Project"; ValueData: ""; Flags: uninsdeletevalue uninsdeletekeyifempty; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\hertx.Project"; ValueType: string; ValueName: ""; ValueData: "{cm:FileType}"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\hertx.Project\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\hertx.exe,0"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\hertx.Project\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\hertx.exe"" ""%1"""; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\Applications\hertx.exe"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\hertx.exe\SupportedTypes"; ValueType: string; ValueName: ".hertx"; ValueData: ""

[Run]
Filename: "{app}\hertx.exe"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

; Kuro pro Windows – instalátor (Inno Setup 6).
;
; Sestavení (dělá CI, viz .github/workflows/desktop.yml):
;   iscc /DVersion=0.1.3 /DSrc=pkg\Kuro /DIcon=kuro.ico /O. desktop\install\kuro.iss
;   → kuro-windows-setup.exe
;
; - Bez práv správce: program do %LOCALAPPDATA%\Programs\Kuro (stejně jako dřív windows.ps1).
; - Zástupce v nabídce Start a (zaškrtávátko) na ploše.
; - Odinstalace v Nastavení → Aplikace; zeptá se, jestli smazat i data.
; - Tichá instalace (aktualizace z aplikace, windows.ps1):
;     kuro-windows-setup.exe /SILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS

#ifndef Version
  #define Version "0.0.0"
#endif
#ifndef Src
  #define Src "..\..\pkg\Kuro"
#endif

[Setup]
; Stejné AppId = aktualizace přes starou verzi (nikdy neměnit).
AppId={{F9FEB122-3058-4036-BD6A-DEE5B78E647D}
AppName=Kuro
AppVersion={#Version}
AppVerName=Kuro {#Version}
AppPublisher=Kuro
AppPublisherURL=https://github.com/ItsCr4zyyy/Kuro
AppSupportURL=https://github.com/ItsCr4zyyy/Kuro/blob/main/docs/desktop.md
AppUpdatesURL=https://github.com/ItsCr4zyyy/Kuro/releases
VersionInfoVersion={#Version}
VersionInfoDescription=Kuro – instalace
PrivilegesRequired=lowest
DefaultDirName={autopf}\Kuro
DisableProgramGroupPage=yes
DisableReadyPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
WizardStyle=modern
#ifdef Icon
SetupIconFile={#Icon}
#endif
UninstallDisplayIcon={app}\kuro.exe
UninstallDisplayName=Kuro
CloseApplications=force
RestartApplications=no
Compression=lzma2/max
SolidCompression=yes
OutputBaseFilename=kuro-windows-setup

[Languages]
Name: "cs"; MessagesFile: "compiler:Languages\Czech.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#Src}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[InstallDelete]
; zbytky po aktualizaci ze zipu (starší verze)
Type: files; Name: "{app}\*.old"

[UninstallDelete]
Type: files; Name: "{app}\*.old"

[Icons]
Name: "{autoprograms}\Kuro"; Filename: "{app}\kuro.exe"; Comment: "Filmy, seriály a anime"
Name: "{autodesktop}\Kuro"; Filename: "{app}\kuro.exe"; Comment: "Filmy, seriály a anime"; Tasks: desktopicon

[Run]
; Bez skipifsilent: po tiché aktualizaci se Kuro zase spustí.
Filename: "{app}\kuro.exe"; Description: "{cm:LaunchProgram,Kuro}"; Flags: nowait postinstall

[Code]
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Data: String;
begin
  if (CurUninstallStep = usPostUninstall) and not UninstallSilent then
  begin
    Data := ExpandConstant('{userappdata}\Kuro');
    if DirExists(Data) and (MsgBox('Smazat i tvoje data (historie, oblíbené, nastavení)?' + #13#10 + Data,
        mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES) then
    begin
      DelTree(Data, True, True, True);
      DelTree(ExpandConstant('{localappdata}\Kuro'), True, True, True);
    end;
  end;
end;

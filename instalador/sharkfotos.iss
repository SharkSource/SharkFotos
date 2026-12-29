; Instalador do SharkFotos (Inno Setup 6), gerado por ferramentas\empacotar.ps1.
;
; Instala só para o usuário atual, sem pedir administrador. O Windows App Runtime vai junto.

#ifndef Versao
  #error Defina a versão: /DVersao=1.2.3
#endif
#ifndef Pacotes
  #error Defina a pasta dos pacotes: /DPacotes=C:\...\target\pacotes
#endif

[Setup]
AppId={{B487723D-150D-418F-BFC2-E62429B42F36}
AppName=SharkFotos
AppVersion={#Versao}
AppPublisher=SharkSource
AppPublisherURL=https://github.com/SharkSource/SharkFotos
AppSupportURL=https://github.com/SharkSource/SharkFotos/issues
VersionInfoVersion={#Versao}
DefaultDirName={localappdata}\Programs\SharkFotos
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
MinVersion=10.0.22000
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
RestartApplications=no
OutputDir={#Pacotes}
OutputBaseFilename=sharkfotos-{#Versao}-instalador
SetupIconFile=..\assets\sharkfotos.ico
UninstallDisplayIcon={app}\SharkFotos.exe
UninstallDisplayName=SharkFotos
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes

[Languages]
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Tasks]
Name: "area"; Description: "Criar um atalho na área de trabalho"; Flags: unchecked

[InstallDelete]
; O Windows App Runtime da versão anterior pode ter outros arquivos.
Type: files; Name: "{app}\*.dll"
Type: files; Name: "{app}\*.pri"
; Até a 0.2.1, o atalho ficava fora da pasta SharkApps.
Type: files; Name: "{userprograms}\SharkFotos.lnk"

[Files]
Source: "{#Pacotes}\x64\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{userprograms}\SharkApps\SharkFotos"; Filename: "{app}\SharkFotos.exe"
Name: "{userdesktop}\SharkFotos"; Filename: "{app}\SharkFotos.exe"; Tasks: area

[Registry]
; O que o app cria quando você o escolhe para abrir as fotos; a desinstalação leva junto.
Root: HKCU; Subkey: "Software\Classes\SharkFotos.Foto"; Flags: dontcreatekey uninsdeletekey
Root: HKCU; Subkey: "Software\SharkFotos"; Flags: dontcreatekey uninsdeletekey
Root: HKCU; Subkey: "Software\RegisteredApplications"; ValueType: none; ValueName: "SharkFotos"; Flags: dontcreatekey uninsdeletevalue

; Fica quando ainda há outro app nela.
[UninstallDelete]
Type: dirifempty; Name: "{userprograms}\SharkApps"
; O instalador que a atualização baixou.
Type: filesandordirs; Name: "{localappdata}\SharkFotos\atualizacao"

[Run]
Filename: "{app}\SharkFotos.exe"; Description: "Abrir o SharkFotos"; Flags: nowait postinstall skipifsilent
Filename: "{app}\SharkFotos.exe"; Parameters: "{code:OQueAbrir}"; Flags: nowait skipifnotsilent; Check: PediuParaAbrir

[Code]
{ O app aberto no meio da troca vê o aviso "instalando", deixa em "reabrir" o que era para abrir e sai;
  veja src\atualizacao.rs. }
function Atualizacao(Nome: String): String;
begin
  Result := ExpandConstant('{localappdata}\SharkFotos\atualizacao\') + Nome;
end;

function PediuParaAbrir: Boolean;
begin
  DeleteFile(Atualizacao('instalando'));
  Result := (ExpandConstant('{param:ABRIR|0}') = '1') or FileExists(Atualizacao('reabrir'));
end;

function OQueAbrir(Parametro: String): String;
var
  Texto: AnsiString;
begin
  Result := '';
  if LoadStringFromFile(Atualizacao('reabrir'), Texto) then
    Result := UTF8Decode(Texto);
  DeleteFile(Atualizacao('reabrir'));
end;

procedure DeinitializeSetup;
begin
  DeleteFile(Atualizacao('instalando'));
  DeleteFile(Atualizacao('reabrir'));
end;

{ Primeiro pede para fechar; só depois força. }
procedure EncerrarPrograma;
var
  Codigo, Vez: Integer;
begin
  for Vez := 1 to 8 do
  begin
    if not Exec(ExpandConstant('{sys}\taskkill.exe'), '/IM SharkFotos.exe', '', SW_HIDE, ewWaitUntilTerminated, Codigo) or (Codigo <> 0) then
      Break;
    Sleep(500);
  end;
  { O que sobra não respondeu ou é o ajudante da atualização, que não tem janela. }
  if Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM SharkFotos.exe', '', SW_HIDE, ewWaitUntilTerminated, Codigo) and (Codigo = 0) then
    Sleep(500);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  EncerrarPrograma;
  DeleteFile(Atualizacao('reabrir'));
  ForceDirectories(Atualizacao(''));
  SaveStringToFile(Atualizacao('instalando'), '', False);
end;

procedure CurUninstallStepChanged(Etapa: TUninstallStep);
var
  Dados: String;
begin
  if Etapa = usUninstall then
    EncerrarPrograma;
  if Etapa = usPostUninstall then
  begin
    Dados := ExpandConstant('{localappdata}\SharkFotos');
    if DirExists(Dados) and (SuppressibleMsgBox('Apagar também os favoritos, as configurações e as miniaturas do SharkFotos? As suas fotos não são tocadas.', mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES) then
      DelTree(Dados, True, True, True);
  end;
end;

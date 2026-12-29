//! As escolhas do usuário, em `%LOCALAPPDATA%\SharkFotos`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use std::{env, fs, thread};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tema {
    #[default]
    Sistema,
    Claro,
    Escuro,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dados {
    /// De quando é o arquivo lido. Outra janela pode gravar nele depois.
    #[serde(skip)]
    marca: Option<SystemTime>,
    /// Pastas mostradas, com tudo o que há dentro. Nada enquanto o usuário não mexer: vale *Imagens*.
    pub pastas: Option<Vec<PathBuf>>,
    pub favoritos: BTreeSet<PathBuf>,
    pub tema: Tema,
    /// Tamanho das miniaturas, de 0 a 3.
    pub tamanho: u8,
    /// Miniaturas quadradas em vez de na proporção da foto.
    pub quadradas: bool,
    pub confirmar_exclusao: bool,
    /// A tira de miniaturas embaixo da foto aberta.
    pub tira: bool,
    /// A roda do mouse passa de foto em vez de mudar o zoom.
    pub roda_passa: bool,
    /// Fotos menores que a janela abrem cheias, e não no tamanho real.
    pub encher: bool,
    /// Segundos de cada foto na apresentação.
    pub apresentacao: u8,
    /// Já leu que alguns formatos só podem ser salvos como cópia.
    pub avisou_da_copia: bool,
    /// Procurar versão nova uma vez por dia e instalar com o app fechado.
    pub atualizar: bool,
}

impl Default for Dados {
    fn default() -> Self {
        Self {
            marca: None,
            pastas: None,
            favoritos: BTreeSet::new(),
            tema: Tema::Sistema,
            tamanho: 1,
            quadradas: false,
            confirmar_exclusao: true,
            tira: false,
            roda_passa: false,
            encher: false,
            apresentacao: 5,
            avisou_da_copia: false,
            atualizar: true,
        }
    }
}

/// `SHARKFOTOS_DADOS` separa os dados de um teste dos reais.
pub fn pasta() -> PathBuf {
    env::var_os("SHARKFOTOS_DADOS").map_or_else(
        || PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_default()).join("SharkFotos"),
        PathBuf::from,
    )
}

impl Dados {
    pub fn ler() -> Self {
        let arquivo = arquivo();
        Self::gravados(&arquivo).unwrap_or_else(|e| {
            // Estragado: guarda uma cópia, para os favoritos não se perderem sem aviso.
            if e.kind() == io::ErrorKind::InvalidData {
                _ = fs::rename(&arquivo, pasta().join("dados-com-defeito.json"));
            }
            Self::default()
        })
    }

    fn gravados(arquivo: &Path) -> io::Result<Self> {
        let marca = marca(arquivo);
        let mut lido = fs::read(arquivo);
        // Um antivírus ou uma cópia de segurança pode segurar o arquivo por um instante.
        for _ in 0..5 {
            match &lido {
                Err(e) if e.kind() != io::ErrorKind::NotFound => {
                    thread::sleep(Duration::from_millis(30));
                    lido = fs::read(arquivo);
                }
                _ => break,
            }
        }
        let d: Self = serde_json::from_slice(&lido?).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Ok(Self { marca, ..d })
    }

    /// Traz o que outra janela gravou depois da última leitura. Diz se havia algo.
    pub fn por_em_dia(&mut self) -> io::Result<bool> {
        self.por_em_dia_com(&arquivo())
    }

    fn por_em_dia_com(&mut self, arquivo: &Path) -> io::Result<bool> {
        let marca = marca(arquivo);
        if marca.is_none() || marca == self.marca {
            return Ok(false);
        }
        match Self::gravados(arquivo) {
            Ok(d) => {
                *self = d;
                Ok(true)
            }
            // Estragado ou apagado agora: o que está nesta janela vale mais.
            Err(e) if matches!(e.kind(), io::ErrorKind::InvalidData | io::ErrorKind::NotFound) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Muda e grava, por cima do que outra janela tiver gravado: sem isto, a última a gravar desfaria as escolhas da
    /// outra. Diz se veio algo dela.
    pub fn mudar(&mut self, f: impl FnOnce(&mut Self)) -> io::Result<bool> {
        self.mudar_em(&arquivo(), f)
    }

    fn mudar_em(&mut self, arquivo: &Path, f: impl FnOnce(&mut Self)) -> io::Result<bool> {
        let veio = self.por_em_dia_com(arquivo);
        f(self);
        // Se o arquivo existe e não pôde ser lido, gravar apagaria o que há nele.
        let veio = veio?;
        por(arquivo, &serde_json::to_vec_pretty(self)?, true)?;
        self.marca = marca(arquivo);
        Ok(veio)
    }
}

fn arquivo() -> PathBuf {
    pasta().join("dados.json")
}

fn marca(arquivo: &Path) -> Option<SystemTime> {
    fs::metadata(arquivo).and_then(|m| m.modified()).ok()
}

/// Nunca deixa o arquivo pela metade.
pub fn gravar(arquivo: &Path, b: &[u8]) -> io::Result<()> {
    por(arquivo, b, false)
}

/// `duravel` espera o disco: uma queda de energia não deixa o nome novo com o arquivo ainda vazio.
fn por(arquivo: &Path, b: &[u8], duravel: bool) -> io::Result<()> {
    if let Some(p) = arquivo.parent() {
        fs::create_dir_all(p)?;
    }
    // Duas janelas podem gravar ao mesmo tempo; cada uma tem o próprio rascunho.
    let novo = arquivo.with_extension(format!("{}.novo", std::process::id()));
    let mut f = fs::File::create(&novo)?;
    f.write_all(b)?;
    if duravel {
        f.sync_all()?;
    }
    drop(f);
    fs::rename(&novo, arquivo)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn duas_janelas_nao_se_apagam() {
        let pasta = env::temp_dir().join(format!("sharkfotos-dados-{}", std::process::id()));
        let arquivo = pasta.join("dados.json");
        let (mut a, mut b) = (Dados::default(), Dados::default());
        assert!(!a.mudar_em(&arquivo, |d| d.tira = true).unwrap());
        // Aberta antes da mudança, a outra janela ainda não sabe dela.
        assert!(
            b.mudar_em(&arquivo, |d| _ = d.favoritos.insert("a.jpg".into()))
                .unwrap()
        );
        assert!(b.tira);
        assert!(
            a.mudar_em(&arquivo, |d| _ = d.favoritos.insert("b.jpg".into()))
                .unwrap()
        );
        assert_eq!(a.favoritos.len(), 2);
        assert!(!a.mudar_em(&arquivo, |d| d.encher = true).unwrap());

        // Preso por outro programa, o arquivo não é trocado por um sem os favoritos.
        use std::os::windows::fs::OpenOptionsExt;
        let preso = fs::File::options().read(true).share_mode(0).open(&arquivo).unwrap();
        let mut c = Dados::default();
        assert!(c.mudar_em(&arquivo, |d| d.tamanho = 3).is_err());
        drop(preso);
        assert_eq!(Dados::gravados(&arquivo).unwrap().favoritos.len(), 2);
        fs::remove_dir_all(pasta).unwrap();
    }
}

//! As escolhas do usuário, em `%LOCALAPPDATA%\SharkFotos`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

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
}

impl Default for Dados {
    fn default() -> Self {
        Self {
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
        let arquivo = pasta().join("dados.json");
        let Ok(b) = fs::read(&arquivo) else {
            return Self::default();
        };
        serde_json::from_slice(&b).unwrap_or_else(|_| {
            // Estragado: guarda uma cópia, para os favoritos não se perderem sem aviso.
            _ = fs::rename(&arquivo, pasta().join("dados-com-defeito.json"));
            Self::default()
        })
    }

    pub fn guardar(&self) -> io::Result<()> {
        gravar(&pasta().join("dados.json"), &serde_json::to_vec_pretty(self)?)
    }
}

/// Nunca deixa o arquivo pela metade.
pub fn gravar(arquivo: &Path, b: &[u8]) -> io::Result<()> {
    if let Some(p) = arquivo.parent() {
        fs::create_dir_all(p)?;
    }
    // Duas janelas podem gravar ao mesmo tempo; cada uma tem o próprio rascunho.
    let novo = arquivo.with_extension(format!("{}.novo", std::process::id()));
    fs::write(&novo, b)?;
    fs::rename(&novo, arquivo)
}

//! Mudar o nome de uma foto e gravá-la com outro tamanho ou formato.

use crate::decod::{self, Imagem, wic};
use crate::{desenho, giro, visor::proteger};
use std::fs;
use std::path::{Path, PathBuf};
use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};
use windows_core::HSTRING;

/// Maior lado aceito ao aumentar uma foto.
pub const MAIOR: u32 = 20_000;

/// Dá outro nome, mantendo a extensão, e devolve o caminho novo.
pub fn renomear(caminho: &Path, nome: &str) -> Result<PathBuf, String> {
    let nome = nome.trim().trim_end_matches('.');
    if nome.is_empty() {
        return Err("o nome está vazio".into());
    }
    if let Some(c) = nome.chars().find(|c| c.is_control() || r#"\/:*?"<>|"#.contains(*c)) {
        return Err(format!("o Windows não aceita “{c}” em nomes"));
    }
    let mut novo = nome.to_string();
    if let Some(e) = caminho.extension() {
        novo = format!("{novo}.{}", e.to_string_lossy());
    }
    let novo = caminho.with_file_name(novo);
    if novo == caminho {
        return Ok(novo);
    }
    // `fs::rename` trocaria um arquivo que já existisse; esta chamada se recusa.
    // SAFETY: os textos vivem durante a chamada.
    unsafe {
        MoveFileExW(
            &HSTRING::from(caminho),
            &HSTRING::from(novo.as_path()),
            MOVE_FILE_FLAGS(0),
        )
    }
    .map(|()| novo)
    .map_err(|e| e.message())
}

/// Os formatos em que o app grava: nome, extensões e a primeira é a que ele usa.
pub const FORMATOS: [(&str, &[&str]); 4] = [
    ("JPEG", &["jpg", "jpeg", "jpe", "jfif"]),
    ("PNG", &["png"]),
    ("TIFF", &["tif", "tiff"]),
    ("BMP", &["bmp", "dib"]),
];

fn formato(caminho: &Path, qualidade: f32) -> Option<wic::Saida> {
    let e = caminho.extension()?.to_str()?.to_ascii_lowercase();
    match FORMATOS.iter().position(|f| f.1.contains(&e.as_str()))? {
        0 => Some(wic::Saida::Jpeg(qualidade)),
        1 => Some(wic::Saida::Png),
        2 => Some(wic::Saida::Tiff),
        _ => Some(wic::Saida::Bmp),
    }
}

/// A foto em pé, no tamanho e nas cores que `em` aceita.
fn preparar(origem: &Path, tamanho: Option<(u32, u32)>, em: wic::Saida) -> Result<Imagem, String> {
    if tamanho.is_some_and(|(l, a)| l == 0 || a == 0 || l.max(a) > MAIOR) {
        return Err(format!("o tamanho vai de 1 a {MAIOR} pontos"));
    }
    let aberta = proteger(|| decod::abrir(origem, None)).map_err(|f| f.to_string())?;
    let mut i = aberta.imagem.orientar(aberta.orientacao);
    if let Some((l, a)) = tamanho {
        i = desenho::redimensionar(&i, l, a);
    }
    if !i.opaca && matches!(em, wic::Saida::Jpeg(_) | wic::Saida::Bmp) {
        // Sem transparência nestes formatos, o fundo fica branco, e não preto.
        for p in i.pixels.as_chunks_mut::<4>().0 {
            let falta = 255 - p[3];
            *p = p.map(|v| v.saturating_add(falta));
        }
        i.opaca = true;
    }
    Ok(i)
}

/// Grava a foto em outro lugar, no formato que a extensão de `destino` pede. Se ele já existir, só é trocado
/// depois de a gravação dar certo.
pub fn exportar(origem: &Path, destino: &Path, tamanho: Option<(u32, u32)>, qualidade: f32) -> Result<(), String> {
    let mesma = |a: &Path, b: &Path| {
        let e = |p: &Path| p.extension().map(|e| e.to_ascii_lowercase());
        e(a) == e(b)
    };
    let rascunho = destino.with_file_name(format!(".sharkfotos-{}.tmp", std::process::id()));
    let r = if tamanho.is_none() && mesma(origem, destino) {
        if fs::canonicalize(origem).is_ok_and(|o| fs::canonicalize(destino).is_ok_and(|d| o == d)) {
            return Err("escolha outro nome ou outra pasta".into());
        }
        fs::copy(origem, &rascunho).map(|_| ()).map_err(|e| e.to_string())
    } else {
        let em = formato(destino, qualidade).ok_or("escolha JPEG, PNG, TIFF ou BMP")?;
        let i = preparar(origem, tamanho, em)?;
        wic::gravar(&rascunho, &i, em, Some(origem)).map_err(|e| e.message())
    };
    let r = r.and_then(|()| {
        if destino.exists() {
            giro::trocar(&rascunho, destino).map_err(|e| e.to_string())
        } else {
            fs::rename(&rascunho, destino).map_err(|e| e.to_string())
        }
    });
    if r.is_err() {
        _ = fs::remove_file(&rascunho);
    }
    r
}

/// Quantos bytes `exportar` gravaria, sem os dados da câmera.
pub fn estimar(origem: &Path, tamanho: (u32, u32), extensao: &str, qualidade: f32) -> Option<u64> {
    let em = formato(Path::new(&format!("x.{extensao}")), qualidade)?;
    let i = preparar(origem, Some(tamanho), em).ok()?;
    Some(wic::codificar(&i, em).ok()?.len() as u64)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn nome_e_tamanho_sem_perder_nada() {
        let p = std::env::temp_dir().join(format!("sharkfotos-arquivo-{}", std::process::id()));
        fs::create_dir_all(&p).unwrap();
        let (a, b) = (p.join("a.png"), p.join("b.png"));
        for f in [&a, &b] {
            wic::gravar(f, &Imagem::nova(8, 4, vec![0; 128]), wic::Saida::Png, None).unwrap();
        }
        assert!(renomear(&a, "b").is_err() && a.exists() && b.exists());
        assert!(renomear(&a, "x/y").is_err());
        assert!(renomear(&a, "  ").is_err());
        assert_eq!(renomear(&a, "férias 1.5 ").unwrap(), p.join("férias 1.5.png"));
        // Só trocar maiúsculas também é renomear.
        assert_eq!(renomear(&b, "B").unwrap(), p.join("B.png"));
        // Outro formato, com o fundo transparente virando branco, e por cima de um que já existe.
        let c = p.join("c.jpg");
        for t in [(4, 2), (16, 8)] {
            exportar(&b, &c, Some(t), 0.9).unwrap();
            let a = decod::abrir(&c, None).unwrap();
            assert!(a.natural == t && a.imagem.pixels.iter().all(|v| *v > 250));
        }
        assert!(estimar(&b, (16, 8), "jpg", 0.9).unwrap() > 100);
        // No mesmo formato e tamanho, é o próprio arquivo.
        let d = p.join("d.PNG");
        exportar(&b, &d, None, 0.9).unwrap();
        assert_eq!(fs::read(&d).unwrap(), fs::read(&b).unwrap());
        assert!(exportar(&b, &b, None, 0.9).is_err() && b.exists());
        assert!(exportar(&b, &c, Some((0, 2)), 0.9).is_err());
        assert!(exportar(&b, &p.join("e.webp"), None, 0.9).is_err());
        assert_eq!(fs::read_dir(&p).unwrap().count(), 4);
        fs::remove_dir_all(p).unwrap();
    }
}

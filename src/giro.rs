//! Grava o giro da foto sem recomprimir nada, e troca um arquivo por outro sem perder a original.

use crate::decod::{Orientacao, Tipo, wic};
use std::path::Path;
use std::{fs, io};
use windows::Win32::Storage::FileSystem::{REPLACEFILE_IGNORE_MERGE_ERRORS, ReplaceFileW};
use windows_core::HSTRING;

/// Se o giro pode ser guardado neste tipo de arquivo.
pub fn guarda(tipo: Tipo) -> bool {
    matches!(tipo, Tipo::Jpeg | Tipo::Tiff)
}

pub fn gravar(caminho: &Path, tipo: Tipo, o: Orientacao) -> Result<(), String> {
    if !guarda(tipo) {
        return Err("este formato não guarda o giro".into());
    }
    let erro = match wic::gravar_giro(caminho, o) {
        Ok(()) => return Ok(()),
        Err(e) => e.message(),
    };
    // Sem lugar reservado, um JPEG sem Exif ainda pode receber um.
    let b = fs::read(caminho).map_err(|e| e.to_string())?;
    let novo = com_exif(&b, o).ok_or(erro)?;
    let rascunho = caminho.with_file_name(format!(".sharkfotos-{}.tmp", std::process::id()));
    fs::write(&rascunho, novo)
        .and_then(|()| trocar(&rascunho, caminho))
        .map_err(|e| {
            _ = fs::remove_file(&rascunho);
            e.to_string()
        })
}

/// Põe `novo` no lugar de `velho`, que mantém a data de criação e as permissões.
pub fn trocar(novo: &Path, velho: &Path) -> io::Result<()> {
    // SAFETY: os textos vivem durante a chamada.
    unsafe {
        ReplaceFileW(
            &HSTRING::from(velho),
            &HSTRING::from(novo),
            None,
            REPLACEFILE_IGNORE_MERGE_ERRORS,
            None,
            None,
        )
    }
    .map_err(|e| io::Error::other(e.message()))
}

/// Acrescenta um Exif só com o giro. `None` se já houver um, para não perder o que ele diz.
fn com_exif(b: &[u8], o: Orientacao) -> Option<Vec<u8>> {
    if !b.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    // Percorre os segmentos do começo; o JFIF, se houver, continua sendo o primeiro.
    let (mut i, mut onde) = (2, 2);
    while let Some(&[0xff, marca, a, z]) = b.get(i..i + 4) {
        if marca == 0xda {
            break;
        }
        let fim = i + 2 + usize::from(u16::from_be_bytes([a, z]));
        if marca == 0xe1 && b.get(i + 4..)?.starts_with(b"Exif\0") {
            return None;
        }
        if marca == 0xe0 && i == 2 {
            onde = fim;
        }
        i = fim;
    }
    let mut v = b.get(..onde)?.to_vec();
    v.extend([0xff, 0xe1, 0, 34]);
    v.extend(b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01");
    v.extend(o.para_exif().to_be_bytes());
    v.extend([0; 6]);
    v.extend(&b[onde..]);
    Some(v)
}

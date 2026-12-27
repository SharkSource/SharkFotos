//! RAW de câmera: mostra a prévia em JPEG que a própria câmera grava dentro do arquivo.
//!
//! Revelar os dados do sensor leva segundos e centenas de megabytes; a prévia costuma ter o tamanho todo e as
//! cores que a câmera escolheu. Sem uma prévia boa, quem abre é o WIC, se a extensão de RAW estiver instalada.

use super::{Aberta, Falha, Orientacao, Pedido, Resultado, Tipo, formato, wic};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

/// Prévias menores que isto no lado maior são só miniaturas.
const MINIMO: u32 = 1000;
const BLOCO: usize = 1 << 20;

pub(super) fn ler(caminho: &Path, p: Pedido) -> Resultado<Aberta> {
    let leitura = |e: std::io::Error| Falha::Leitura(e.to_string());
    let mut f = File::open(caminho).map_err(leitura)?;
    let previas = previas(&mut f).map_err(leitura)?;
    let maior = previas
        .into_iter()
        .max_by_key(|p| u64::from(p.largura) * u64::from(p.altura));
    let previa = maior
        .filter(|p| p.largura.max(p.altura) >= MINIMO)
        .ok_or_else(|| formato("sem prévia embutida"))?;
    let jpeg = extrair(&mut f, previa.onde).map_err(leitura)?;
    let mut inicio = vec![0; 64 * 1024];
    f.seek(SeekFrom::Start(0)).map_err(leitura)?;
    let n = f.read(&mut inicio).map_err(leitura)?;
    // O giro costuma estar só no RAW, e não na prévia.
    let giro = orientacao(&inicio[..n]);
    wic::ler_bytes(&jpeg, p, Tipo::Raw, giro)
}

#[derive(Debug, PartialEq)]
struct Previa {
    onde: u64,
    largura: u32,
    altura: u32,
}

/// Procura começos de JPEG no arquivo inteiro, sem carregá-lo de uma vez.
fn previas(f: &mut File) -> std::io::Result<Vec<Previa>> {
    let mut onde = Vec::new();
    let mut bloco = vec![0; BLOCO + 2];
    let (mut base, mut sobra) = (0u64, 0);
    f.seek(SeekFrom::Start(0))?;
    loop {
        let n = f.read(&mut bloco[sobra..])?;
        if n == 0 {
            break;
        }
        let cheio = sobra + n;
        for (i, t) in bloco[..cheio].windows(3).enumerate() {
            if t == [0xff, 0xd8, 0xff] {
                onde.push(base + i as u64);
            }
        }
        // Os dois últimos bytes podem ser o começo de um que continua no próximo bloco.
        sobra = cheio.min(2);
        bloco.copy_within(cheio - sobra..cheio, 0);
        base += (cheio - sobra) as u64;
    }
    let mut achadas = Vec::new();
    for o in onde {
        f.seek(SeekFrom::Start(o + 2))?;
        if let Some((largura, altura)) = medidas(&mut BufReader::with_capacity(4096, &mut *f)) {
            achadas.push(Previa {
                onde: o,
                largura,
                altura,
            });
        }
    }
    Ok(achadas)
}

/// Segue os segmentos até o que traz o tamanho. O JPEG sem perdas, usado nos dados do sensor, fica de fora.
fn medidas(r: &mut (impl Read + Seek)) -> Option<(u32, u32)> {
    for _ in 0..64 {
        let mut b = [0; 4];
        r.read_exact(&mut b).ok()?;
        let tamanho = i64::from(u16::from_be_bytes([b[2], b[3]]));
        if b[0] != 0xff || tamanho < 2 {
            return None;
        }
        match b[1] {
            0xc0..=0xc2 => {
                let mut q = [0; 5];
                r.read_exact(&mut q).ok()?;
                let (a, l) = (u16::from_be_bytes([q[1], q[2]]), u16::from_be_bytes([q[3], q[4]]));
                return (q[0] == 8 && l > 0 && a > 0).then_some((l.into(), a.into()));
            }
            0xc4 | 0xdb | 0xdd | 0xe0..=0xef | 0xfe => {
                r.seek_relative(tamanho - 2).ok()?;
            }
            _ => return None,
        }
    }
    None
}

/// Copia o JPEG até o fim dele: dentro dos dados, um `ff` nunca é seguido de `d9`.
fn extrair(f: &mut File, onde: u64) -> std::io::Result<Vec<u8>> {
    f.seek(SeekFrom::Start(onde))?;
    let mut v = Vec::new();
    // Os segmentos do começo podem ter uma miniatura inteira, com o próprio fim: são pulados.
    let mut de = 2;
    let mut nos_dados = false;
    loop {
        let antes = v.len();
        if (&mut *f).take(BLOCO as u64).read_to_end(&mut v)? == 0 {
            return Ok(v);
        }
        while !nos_dados && de + 4 <= v.len() {
            nos_dados = v[de + 1] == 0xda || v[de] != 0xff;
            de += 2 + usize::from(u16::from_be_bytes([v[de + 2], v[de + 3]]));
        }
        if nos_dados {
            let inicio = de.max(antes.saturating_sub(1)).min(v.len());
            if let Some(i) = v[inicio..].windows(2).position(|t| t == [0xff, 0xd9]) {
                v.truncate(inicio + i + 2);
                return Ok(v);
            }
        }
    }
}

/// O giro gravado no cabeçalho do RAW, que é um TIFF ou, nos CR3, tem um dentro da caixa `CMT1`.
fn orientacao(b: &[u8]) -> Option<Orientacao> {
    let tiff = match b.windows(4).position(|t| t == b"CMT1") {
        Some(i) => &b[i + 4..],
        None => b,
    };
    let grande = match tiff.get(..2)? {
        b"II" => false,
        b"MM" => true,
        _ => return None,
    };
    let curto = |o: usize| {
        let v = tiff.get(o..o + 2)?.try_into().ok()?;
        Some(if grande {
            u16::from_be_bytes(v)
        } else {
            u16::from_le_bytes(v)
        })
    };
    let longo = |o: usize| {
        let v = tiff.get(o..o + 4)?.try_into().ok()?;
        Some(if grande {
            u32::from_be_bytes(v)
        } else {
            u32::from_le_bytes(v)
        } as usize)
    };
    let ifd = longo(4)?;
    (0..usize::from(curto(ifd)?))
        .map(|i| ifd + 2 + i * 12)
        .find(|&e| curto(e) == Some(0x0112))
        .and_then(|e| curto(e + 8))
        .map(Orientacao::do_exif)
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn giro_do_cabecalho() {
        let mut t = b"II*\0\x08\0\0\0\x02\0".to_vec();
        t.extend([0x00, 0x01, 3, 0, 1, 0, 0, 0, 9, 0, 0, 0]);
        t.extend([0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0]);
        assert_eq!(orientacao(&t), Some(Orientacao::do_exif(6)));
        let mut cr3 = b"\0\0\0\x18ftypcrx \0\0\0\x30CMT1".to_vec();
        cr3.extend(&t);
        assert_eq!(orientacao(&cr3), Some(Orientacao::do_exif(6)));
        assert_eq!(orientacao(&t[..12]), None);
        assert_eq!(orientacao(b""), None);
    }

    #[test]
    fn tamanho_do_jpeg() {
        let normal = [0xff, 0xdb, 0, 3, 7, 0xff, 0xc0, 0, 11, 8, 0x04, 0x38, 0x07, 0x80, 3];
        assert_eq!(medidas(&mut Cursor::new(normal)), Some((1920, 1080)));
        // Sem perdas (c3): são os dados do sensor.
        let sensor = [0xff, 0xc3, 0, 11, 14, 0x04, 0x38, 0x07, 0x80, 3];
        assert_eq!(medidas(&mut Cursor::new(sensor)), None);
        assert_eq!(medidas(&mut Cursor::new([0xff, 0xdb, 0, 0])), None);
    }
}

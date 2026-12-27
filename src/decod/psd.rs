//! Photoshop: lê a imagem final, que o programa grava depois das camadas.

use super::{Imagem, Resultado, conferir, cor::do_linear, formato};

struct Leitor<'a>(&'a [u8]);

impl<'a> Leitor<'a> {
    fn pegar(&mut self, n: usize) -> Resultado<&'a [u8]> {
        let (a, b) = self
            .0
            .split_at_checked(n)
            .ok_or_else(|| formato("arquivo incompleto"))?;
        self.0 = b;
        Ok(a)
    }

    fn curto(&mut self) -> Resultado<u16> {
        self.pegar(2).map(|b| u16::from_be_bytes([b[0], b[1]]))
    }

    fn longo(&mut self) -> Resultado<u32> {
        self.pegar(4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
}

pub(super) fn ler(b: &[u8]) -> Resultado<Imagem> {
    let mut r = Leitor(b);
    if r.pegar(4)? != b"8BPS" {
        return Err(formato("não é do Photoshop"));
    }
    let grande = r.curto()? == 2;
    r.pegar(6)?;
    let canais = usize::from(r.curto()?);
    let (altura, largura) = (r.longo()?, r.longo()?);
    conferir(largura, altura)?;
    let (bits, modo) = (r.curto()?, r.curto()?);
    let n = r.longo()? as usize;
    let paleta = r.pegar(n)?;
    let n = r.longo()? as usize;
    r.pegar(n)?;
    let n = if grande {
        ((r.longo()? as usize) << 32) | r.longo()? as usize
    } else {
        r.longo()? as usize
    };
    // Com camadas, um número negativo delas diz que o primeiro canal extra é a transparência.
    let camadas = r.pegar(n)?;
    let onde = if grande { 8 } else { 4 };
    let transparente = camadas.get(onde).is_some_and(|b| b & 0x80 != 0);

    let cores = match modo {
        0 | 1 | 2 | 8 => 1,
        3 | 9 => 3,
        4 => 4,
        _ => return Err(formato("modo de cor do Photoshop sem suporte")),
    };
    if canais < cores {
        return Err(formato("faltam canais"));
    }
    let usados = cores + usize::from(transparente && canais > cores);
    let linha = match bits {
        1 => (largura as usize).div_ceil(8),
        8 | 16 | 32 => largura as usize * usize::from(bits / 8),
        _ => return Err(formato("profundidade de cor sem suporte")),
    };
    let linhas = canais * altura as usize;
    let mut planos = Vec::new();
    match r.curto()? {
        0 => planos.extend_from_slice(r.pegar(linha * altura as usize * usados)?),
        1 => {
            let tamanhos = (0..linhas)
                .map(|_| {
                    if grande {
                        r.longo().map(|n| n as usize)
                    } else {
                        r.curto().map(usize::from)
                    }
                })
                .collect::<Resultado<Vec<_>>>()?;
            for &n in &tamanhos[..usados * altura as usize] {
                let ate = planos.len() + linha;
                descompactar(r.pegar(n)?, &mut planos, ate);
                planos.resize(ate, 0);
            }
        }
        _ => return Err(formato("compactação do Photoshop sem suporte")),
    }

    let plano = linha * altura as usize;
    let valor = |canal: usize, x: usize, y: usize| {
        let o = canal * plano + y * linha;
        match bits {
            1 => (!planos[o + x / 8] >> (7 - x % 8) & 1) * 255,
            8 => planos[o + x],
            16 => planos[o + x * 2],
            _ => {
                let v = f32::from_be_bytes(planos[o + x * 4..][..4].try_into().unwrap());
                if canal < cores {
                    do_linear(v)
                } else {
                    (v.clamp(0.0, 1.0) * 255.0) as u8
                }
            }
        }
    };
    let mut pixels = Vec::with_capacity(largura as usize * altura as usize * 4);
    for y in 0..altura as usize {
        for x in 0..largura as usize {
            let c = |canal| valor(canal, x, y);
            let [vermelho, verde, azul] = match modo {
                2 => {
                    let i = usize::from(c(0));
                    [0, 256, 512].map(|p| paleta.get(p + i).copied().unwrap_or(0))
                }
                3 => [c(0), c(1), c(2)],
                4 => {
                    // Gravado ao contrário: 255 é sem tinta.
                    let k = u32::from(c(3));
                    [0, 1, 2].map(|i| (u32::from(c(i)) * k / 255) as u8)
                }
                9 => do_lab(c(0), c(1), c(2)),
                _ => [c(0); 3],
            };
            let a = if usados > cores { c(cores) } else { 255 };
            pixels.extend([vermelho, verde, azul, a]);
        }
    }
    Ok(Imagem::de_rgba(largura, altura, pixels))
}

/// PackBits: um número diz se os próximos bytes são copiados ou se um deles se repete.
fn descompactar(mut b: &[u8], saida: &mut Vec<u8>, ate: usize) {
    while let [n, resto @ ..] = b {
        if saida.len() >= ate {
            break;
        }
        let n = *n as i8;
        b = if n >= 0 {
            let q = (n as usize + 1).min(resto.len());
            saida.extend_from_slice(&resto[..q]);
            &resto[q..]
        } else if n != -128 && !resto.is_empty() {
            saida.extend(std::iter::repeat_n(resto[0], 1 + usize::from(n.unsigned_abs())));
            &resto[1..]
        } else {
            resto
        };
    }
    saida.truncate(ate);
}

fn do_lab(l: u8, a: u8, b: u8) -> [u8; 3] {
    let fy = (f32::from(l) / 2.55 + 16.0) / 116.0;
    let fx = fy + (f32::from(a) - 128.0) / 500.0;
    let fz = fy - (f32::from(b) - 128.0) / 200.0;
    let g = |t: f32| {
        if t > 6.0 / 29.0 {
            t * t * t
        } else {
            (t - 4.0 / 29.0) * 0.128_418_55
        }
    };
    // Branco D50, já com a adaptação para o D65 do sRGB.
    let (x, y, z) = (g(fx) * 0.964_22, g(fy), g(fz) * 0.825_21);
    [
        3.133_856 * x - 1.616_867 * y - 0.490_615 * z,
        -0.978_768 * x + 1.916_142 * y + 0.033_454 * z,
        0.071_945 * x - 0.228_991 * y + 1.405_243 * z,
    ]
    .map(do_linear)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn arquivo(canais: u16, modo: u16, compactado: u16, dados: &[u8]) -> Vec<u8> {
        let mut v = b"8BPS\0\x01\0\0\0\0\0\0".to_vec();
        v.extend(canais.to_be_bytes());
        v.extend([0, 0, 0, 1, 0, 0, 0, 2, 0, 8]);
        v.extend(modo.to_be_bytes());
        v.extend([0; 12]);
        v.extend(compactado.to_be_bytes());
        v.extend(dados);
        v
    }

    #[test]
    fn cores_lidas() {
        let i = ler(&arquivo(3, 3, 0, &[255, 1, 0, 2, 9, 3])).unwrap();
        assert_eq!((i.largura, i.altura), (2, 1));
        assert_eq!(i.pixels, [9, 0, 255, 255, 3, 2, 1, 255]);
        // Repetição de dois e cópia de dois.
        let i = ler(&arquivo(1, 1, 1, &[0, 2, 0xff, 7])).unwrap();
        assert_eq!(i.pixels, [7, 7, 7, 255, 7, 7, 7, 255]);
    }

    #[test]
    fn estragados_dao_erro() {
        let bom = arquivo(3, 3, 0, &[255, 1, 0, 2, 9, 3]);
        for n in 0..bom.len() {
            assert!(ler(&bom[..n]).is_err(), "cortado em {n}");
        }
        assert!(ler(&arquivo(1, 3, 0, &[1; 6])).is_err());
        // A linha compactada acaba antes: o resto fica preto.
        assert_eq!(ler(&arquivo(1, 1, 1, &[0, 2, 0, 9])).unwrap().pixels[4], 0);
    }

    #[test]
    fn lab_neutro() {
        assert_eq!(do_lab(0, 128, 128), [0, 0, 0]);
        assert!(do_lab(255, 128, 128).iter().all(|&c| c >= 253));
    }
}

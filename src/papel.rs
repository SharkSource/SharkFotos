//! Onde a foto fica na folha. As medidas são em pontos de 1/96 de polegada, os do Windows ao imprimir, e as
//! regras são as do Fotos.

pub const POLEGADA: f32 = 96.0;
const MILIMETRO: f32 = POLEGADA / 25.4;

/// Nome e lados, em pontos. O primeiro ocupa a folha.
pub const TAMANHOS: [(&str, Option<(f32, f32)>); 8] = [
    ("Página inteira", None),
    ("8 x 10 pol", Some((8.0 * POLEGADA, 10.0 * POLEGADA))),
    ("5 x 7 pol", Some((5.0 * POLEGADA, 7.0 * POLEGADA))),
    ("4 x 6 pol", Some((4.0 * POLEGADA, 6.0 * POLEGADA))),
    ("100 x 148 mm (Hagaki)", Some((100.0 * MILIMETRO, 148.0 * MILIMETRO))),
    ("3,5 x 5 pol", Some((3.5 * POLEGADA, 5.0 * POLEGADA))),
    ("2,5 x 3,5 pol (Carteira)", Some((2.5 * POLEGADA, 3.5 * POLEGADA))),
    ("6 x 8 cm (Carteira)", Some((60.0 * MILIMETRO, 80.0 * MILIMETRO))),
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quadro {
    pub x: f32,
    pub y: f32,
    pub largura: f32,
    pub altura: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Escolhas {
    /// Posição em `TAMANHOS`.
    pub tamanho: usize,
    /// A mesma margem dos quatro lados, mesmo que a impressora alcance mais em algum.
    pub uniforme: bool,
    /// A foto inteira, sem cortar o que passa do quadro.
    pub inteira: bool,
}

/// O quadro que a foto pode ocupar e o lugar dela, que passa do quadro quando é cortada. `util` é o que a
/// impressora alcança, e `foto` é o tamanho em pixels.
pub fn arrumar(folha: (f32, f32), util: Quadro, foto: (u32, u32), e: Escolhas) -> (Quadro, Quadro) {
    let mut margens = [
        util.x,
        util.y,
        folha.0 - util.x - util.largura,
        folha.1 - util.y - util.altura,
    ]
    .map(|m| m.max(0.0));
    if e.uniforme {
        margens = [margens.into_iter().fold(0.0, f32::max); 4];
    }
    let [esquerda, alto, direita, baixo] = margens;
    let area = (folha.0 - esquerda - direita, folha.1 - alto - baixo);
    let quadro = match TAMANHOS.get(e.tamanho).and_then(|t| t.1) {
        None => area,
        // O lado maior acompanha o da folha.
        Some((menor, maior)) => {
            let (l, a) = if folha.0 > folha.1 {
                (maior, menor)
            } else {
                (menor, maior)
            };
            (l.min(area.0), a.min(area.1))
        }
    };
    let foto = (foto.0.max(1) as f32, foto.1.max(1) as f32);
    let (x, y) = (quadro.0 / foto.0, quadro.1 / foto.1);
    // Ampliar uma foto pequena só mostraria os pixels.
    let escala = if e.inteira { x.min(y) } else { x.max(y) }.min(1.0);
    let no_meio = |(l, a): (f32, f32)| Quadro {
        x: esquerda + (area.0 - l) / 2.0,
        y: alto + (area.1 - a) / 2.0,
        largura: l,
        altura: a,
    };
    (no_meio(quadro), no_meio((foto.0 * escala, foto.1 * escala)))
}

#[cfg(test)]
mod testes {
    use super::*;

    /// A4 deitada, em uma impressora que alcança a folha toda.
    const FOLHA: (f32, f32) = (297.0 * MILIMETRO, 210.0 * MILIMETRO);
    const TUDO: Quadro = Quadro {
        x: 0.0,
        y: 0.0,
        largura: FOLHA.0,
        altura: FOLHA.1,
    };

    /// O que aparece da foto, em milímetros.
    fn visivel(foto: (u32, u32), tamanho: usize, inteira: bool) -> (f32, f32) {
        let e = Escolhas {
            tamanho,
            inteira,
            uniforme: false,
        };
        let (q, l) = arrumar(FOLHA, TUDO, foto, e);
        (l.largura.min(q.largura) / MILIMETRO, l.altura.min(q.altura) / MILIMETRO)
    }

    /// Medidas tiradas da prévia do Fotos, com erro de até 3 mm.
    #[test]
    fn iguais_as_do_fotos() {
        for (foto, tamanho, inteira, esperado) in [
            ((450, 600), 0, false, (119.0, 158.8)),
            ((450, 600), 2, false, (119.0, 127.0)),
            ((450, 600), 2, true, (95.3, 127.0)),
            ((500, 300), 1, true, (132.3, 79.4)),
            ((500, 300), 6, false, (88.9, 63.5)),
            ((500, 300), 6, true, (88.9, 53.3)),
            ((4000, 3000), 0, false, (297.0, 210.0)),
            ((4000, 3000), 0, true, (280.0, 210.0)),
            ((4000, 3000), 1, false, (254.0, 203.2)),
            ((4000, 3000), 1, true, (254.0, 190.5)),
            ((4000, 3000), 2, true, (169.3, 127.0)),
        ] {
            let v = visivel(foto, tamanho, inteira);
            let perto = (v.0 - esperado.0).abs() < 1.0 && (v.1 - esperado.1).abs() < 1.0;
            assert!(perto, "{foto:?} {tamanho} {inteira}: {v:?}, e não {esperado:?}");
        }
    }

    #[test]
    fn respeita_as_margens() {
        let util = Quadro {
            x: 10.0,
            y: 20.0,
            largura: FOLHA.0 - 40.0,
            altura: FOLHA.1 - 25.0,
        };
        let quadro = |uniforme| {
            let e = Escolhas {
                uniforme,
                ..Default::default()
            };
            arrumar(FOLHA, util, (4000, 3000), e).0
        };
        assert_eq!(quadro(false), util);
        let u = quadro(true);
        assert!((u.x - 30.0).abs() < 0.01 && (u.y - 30.0).abs() < 0.01);
        assert!((FOLHA.0 - u.largura - 60.0).abs() < 0.01);
    }
}

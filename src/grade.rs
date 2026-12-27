//! Reparte as fotos em linhas que preenchem a largura, com um título por mês.

use crate::acervo::Acervo;
use crate::tempo;

pub const VAO: f64 = 4.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Linha {
    /// Texto, primeira foto do grupo e quantas são.
    Titulo(String, u32, u32),
    /// Posições na lista de fotos à vista: da primeira até antes da segunda.
    Fotos(u32, u32),
}

fn proporcao(a: &Acervo, i: u32, quadradas: bool) -> f64 {
    if quadradas {
        1.0
    } else {
        a.itens[i as usize].proporcao()
    }
}

pub fn montar(a: &Acervo, fotos: &[u32], largura: f64, altura: f64, quadradas: bool) -> Vec<Linha> {
    let mut linhas = Vec::new();
    let mut de = 0;
    while de < fotos.len() {
        let mes = |i: usize| {
            let d = tempo::local(a.itens[fotos[i] as usize].momento());
            (d.ano, d.mes)
        };
        let este = mes(de);
        let ate = (de..fotos.len()).find(|&i| mes(i) != este).unwrap_or(fotos.len());
        let nome = tempo::local(a.itens[fotos[de] as usize].momento()).mes_e_ano();
        linhas.push(Linha::Titulo(nome, de as u32, (ate - de) as u32));
        let mut inicio = de;
        let mut soma = 0.0;
        for (i, &foto) in fotos.iter().enumerate().take(ate).skip(de) {
            let l = proporcao(a, foto, quadradas) * altura;
            // Quebra onde a linha fica mais perto da largura certa.
            let cheia = soma + l - largura;
            if i > inicio && cheia > 0.0 && (quadradas || cheia > largura - soma) {
                linhas.push(Linha::Fotos(inicio as u32, i as u32));
                (inicio, soma) = (i, 0.0);
            }
            soma += l + VAO;
        }
        linhas.push(Linha::Fotos(inicio as u32, ate as u32));
        de = ate;
    }
    linhas
}

/// Largura de cada foto da linha. Todas mudam um pouco para a linha acabar junto da borda; uma linha com
/// poucas, no fim do mês, fica como está.
pub fn larguras(a: &Acervo, fotos: &[u32], largura: f64, altura: f64, quadradas: bool) -> Vec<f64> {
    let v: Vec<f64> = fotos.iter().map(|&i| proporcao(a, i, quadradas) * altura).collect();
    let util = largura - VAO * (v.len() as f64 - 1.0);
    let e = util / v.iter().sum::<f64>();
    let e = if quadradas {
        // Colunas alinhadas de uma linha para a outra.
        let n = ((largura + VAO) / (altura + VAO)).floor().max(1.0);
        (largura - VAO * (n - 1.0)) / (n * altura)
    } else if e > 1.35 {
        1.0
    } else {
        e
    };
    v.into_iter().map(|l| l * e).collect()
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::acervo::Acervo;

    fn acervo(n: usize) -> Acervo {
        let mut a = Acervo::default();
        a.itens = (0..n)
            .map(|i| {
                let (l, h) = [(4000, 3000), (3000, 4000), (0, 0), (9000, 1000)][i % 4];
                serde_json::from_value(serde_json::json!({
                    "nome": i.to_string(), "bytes": 1, "tirada": i64::MIN + 1, "largura": l, "altura": h,
                    // Um dia entre uma e outra, no meio do dia.
                    "modificada": 1_798_383_600i64 - i as i64 * 86400,
                }))
                .unwrap()
            })
            .collect();
        a
    }

    #[test]
    fn todas_aparecem_uma_vez_e_cabem() {
        let a = acervo(200);
        let fotos: Vec<u32> = (0..200).collect();
        for quadradas in [false, true] {
            for largura in [300.0, 900.0, 1711.0] {
                let mut proxima = 0;
                for l in montar(&a, &fotos, largura, 180.0, quadradas) {
                    let Linha::Fotos(de, ate) = l else { continue };
                    assert_eq!(de, proxima);
                    assert!(ate > de);
                    proxima = ate;
                    let v = larguras(&a, &fotos[de as usize..ate as usize], largura, 180.0, quadradas);
                    let soma = v.iter().sum::<f64>() + VAO * (v.len() as f64 - 1.0);
                    assert!(soma <= largura + 0.01, "{soma} em {largura}");
                }
                assert_eq!(proxima, 200);
            }
        }
    }

    #[test]
    fn um_titulo_por_mes() {
        let a = acervo(40);
        let l = montar(&a, &(0..40).collect::<Vec<_>>(), 800.0, 180.0, false);
        let titulos: Vec<_> = l
            .iter()
            .filter_map(|l| match l {
                Linha::Titulo(t, _, n) => Some((t.as_str(), *n)),
                Linha::Fotos(..) => None,
            })
            .collect();
        assert_eq!(titulos, [("Dezembro de 2026", 27), ("Novembro de 2026", 13)]);
        assert!(montar(&a, &[], 800.0, 180.0, false).is_empty());
    }
}

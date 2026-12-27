//! O retângulo de recorte: qual alça o ponteiro pegou e para onde ela pode ir.

/// Em pontos da foto em pé.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quadro {
    pub x: f64,
    pub y: f64,
    pub largura: f64,
    pub altura: f64,
}

/// O que se move: -1 é a borda de cima ou da esquerda, 1 a outra, e 0 nenhuma. `(0, 0)` leva o quadro todo.
pub type Alca = (i8, i8);

/// Menor lado aceito.
const MINIMO: f64 = 16.0;

impl Quadro {
    pub fn inteiro((l, a): (f64, f64)) -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            largura: l,
            altura: a,
        }
    }

    /// O mesmo pedaço depois de a foto, de tamanho `(l, a)`, dar um quarto de volta no sentido do relógio.
    pub fn girado(&self, (_, a): (f64, f64)) -> Self {
        Self {
            x: a - self.y - self.altura,
            y: self.x,
            largura: self.altura,
            altura: self.largura,
        }
    }

    pub fn espelhado(&self, (l, _): (f64, f64)) -> Self {
        Self {
            x: l - self.x - self.largura,
            ..*self
        }
    }

    /// A alça a até `alcance` do ponto; dentro do quadro, ele todo.
    pub fn alca(&self, (x, y): (f64, f64), alcance: f64) -> Option<Alca> {
        let lado = |v: f64, de: f64, n: f64| {
            // Em um quadro estreito, vale a borda mais próxima.
            let (a, b) = ((v - de).abs(), (v - de - n).abs());
            if a.min(b) > alcance {
                0
            } else if a <= b {
                -1
            } else {
                1
            }
        };
        let dentro = |v: f64, de: f64, n: f64| v >= de - alcance && v <= de + n + alcance;
        (dentro(x, self.x, self.largura) && dentro(y, self.y, self.altura))
            .then(|| (lado(x, self.x, self.largura), lado(y, self.y, self.altura)))
    }

    /// O quadro depois de a alça andar, sem sair da foto. `proporcao` é a largura sobre a altura.
    pub fn mover(&self, alca: Alca, (dx, dy): (f64, f64), foto: (f64, f64), proporcao: Option<f64>) -> Self {
        if alca == (0, 0) {
            return Self {
                x: (self.x + dx).clamp(0.0, foto.0 - self.largura),
                y: (self.y + dy).clamp(0.0, foto.1 - self.altura),
                ..*self
            };
        }
        let eixo = |lado: i8, de: f64, n: f64, d: f64, max: f64| {
            let minimo = MINIMO.min(max);
            match lado {
                -1 => {
                    let novo = (de + d).clamp(0.0, (de + n - minimo).max(0.0));
                    (novo, de + n - novo)
                }
                1 => (de, (n + d).clamp(minimo.min(max - de), max - de)),
                _ => (de, n),
            }
        };
        let (x, largura) = eixo(alca.0, self.x, self.largura, dx, foto.0);
        let (y, altura) = eixo(alca.1, self.y, self.altura, dy, foto.1);
        let q = Self { x, y, largura, altura };
        match proporcao {
            Some(p) => self.na_proporcao(q, alca, foto, p),
            None => q,
        }
    }

    /// Acerta o quadro novo à proporção, com o lado oposto ao da alça parado.
    fn na_proporcao(&self, q: Self, alca: Alca, foto: (f64, f64), p: f64) -> Self {
        // Espaço até a borda da foto, a partir do lado parado.
        let folga = |lado: i8, de: f64, n: f64, max: f64| match lado {
            -1 => de + n,
            1 => max - de,
            _ => (de + n / 2.0).min(max - de - n / 2.0) * 2.0,
        };
        let cabe = (
            folga(alca.0, self.x, self.largura, foto.0),
            folga(alca.1, self.y, self.altura, foto.1),
        );
        let quer = match alca {
            (0, _) => q.altura * p,
            (_, 0) => q.largura,
            _ => q.largura.max(q.altura * p),
        };
        let largura = quer.min(cabe.0).min(cabe.1 * p);
        let altura = largura / p;
        let onde = |lado: i8, de: f64, n: f64, novo: f64| match lado {
            -1 => de + n - novo,
            1 => de,
            _ => de + (n - novo) / 2.0,
        };
        Self {
            x: onde(alca.0, self.x, self.largura, largura),
            y: onde(alca.1, self.y, self.altura, altura),
            largura,
            altura,
        }
    }

    /// O maior quadro com esta proporção, no meio do atual.
    pub fn com_proporcao(&self, p: f64) -> Self {
        let largura = self.largura.min(self.altura * p);
        let altura = largura / p;
        Self {
            x: self.x + (self.largura - largura) / 2.0,
            y: self.y + (self.altura - altura) / 2.0,
            largura,
            altura,
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const FOTO: (f64, f64) = (400.0, 300.0);
    const Q: Quadro = Quadro {
        x: 100.0,
        y: 100.0,
        largura: 200.0,
        altura: 100.0,
    };

    #[test]
    fn alcas() {
        assert_eq!(Q.alca((102.0, 98.0), 8.0), Some((-1, -1)));
        assert_eq!(Q.alca((200.0, 203.0), 8.0), Some((0, 1)));
        assert_eq!(Q.alca((200.0, 150.0), 8.0), Some((0, 0)));
        assert_eq!(Q.alca((50.0, 150.0), 8.0), None);
    }

    #[test]
    fn nunca_sai_da_foto_nem_some() {
        for alca in [
            (-1, -1),
            (0, -1),
            (1, -1),
            (-1, 0),
            (0, 0),
            (1, 0),
            (-1, 1),
            (0, 1),
            (1, 1),
        ] {
            for d in [(-999.0, -999.0), (999.0, 999.0), (-999.0, 999.0), (13.0, -7.0)] {
                for p in [None, Some(1.0), Some(16.0 / 9.0), Some(0.5)] {
                    let q = Q.mover(alca, d, FOTO, p);
                    let caso = format!("{alca:?} {d:?} {p:?} {q:?}");
                    assert!(q.x >= -1e-9 && q.y >= -1e-9, "{caso}");
                    assert!(
                        q.x + q.largura <= FOTO.0 + 1e-9 && q.y + q.altura <= FOTO.1 + 1e-9,
                        "{caso}"
                    );
                    assert!(q.largura >= 7.9 && q.altura >= 7.9, "{caso}");
                    if let Some(p) = p.filter(|_| alca != (0, 0)) {
                        assert!((q.largura / q.altura - p).abs() < 1e-6, "{caso}");
                    }
                }
            }
        }
    }

    #[test]
    fn lado_oposto_parado() {
        let q = Q.mover((1, 1), (20.0, 10.0), FOTO, None);
        assert_eq!((q.x, q.y, q.largura, q.altura), (100.0, 100.0, 220.0, 110.0));
        let q = Q.mover((-1, 0), (-20.0, 0.0), FOTO, None);
        assert_eq!((q.x, q.largura), (80.0, 220.0));
        assert_eq!(
            Q.com_proporcao(1.0),
            Quadro {
                x: 150.0,
                y: 100.0,
                largura: 100.0,
                altura: 100.0
            }
        );
    }
}

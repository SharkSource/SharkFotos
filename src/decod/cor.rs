//! De ponto flutuante linear, como nas imagens de alta faixa dinâmica, para sRGB.

/// Curva do sRGB; o que passa do branco é cortado.
pub fn do_linear(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let s = if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0 + 0.5) as u8
}

#[cfg(test)]
mod testes {
    use super::do_linear;

    #[test]
    fn curva() {
        assert_eq!([0.0, 1.0, 9.0, -1.0, f32::NAN].map(do_linear), [0, 255, 255, 0, 0]);
        assert_eq!(do_linear(0.214), 127);
    }
}

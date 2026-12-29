pub mod acervo;
pub mod animacao;
pub mod arquivo;
pub mod atualizacao;
pub mod dados;
pub mod decod;
pub mod desenho;
pub mod edicao;
pub mod giro;
pub mod grade;
pub mod miniaturas;
pub mod papel;
pub mod propriedades;
pub mod recorte;
pub mod tela;
pub mod tempo;
pub mod vigia;
pub mod visor;
pub mod vista;

use std::sync::{Mutex, MutexGuard};

/// Tranca mesmo que outra thread tenha quebrado com a trava na mão: melhor seguir do que cair junto.
pub fn trancar<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

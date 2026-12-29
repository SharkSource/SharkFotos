#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(non_snake_case)] // o executável se chama SharkFotos

mod impressao;
mod roda;
mod sistema;
mod ui;

fn main() -> windows_core::Result<()> {
    if nucleo::atualizacao::comecar() {
        return Ok(());
    }
    nucleo::atualizacao::vigiar();
    ui::abrir()
}

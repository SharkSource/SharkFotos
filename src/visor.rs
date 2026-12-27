//! A foto aberta: lê na ordem do que faz mais falta e entrega à `Tela`.
//!
//! Uma thread só decodifica. Primeiro a foto pedida, depois os detalhes do zoom e, por fim, a próxima foto, que
//! fica pronta na memória para a troca ser imediata. Pedidos que perderam a vez são descartados.

use crate::animacao::{self, Animacao};
use crate::decod::{self, Aberta, Falha, Orientacao, Regiao, Tipo};
use crate::recorte::Quadro;
use crate::tela::{Aviso, Corrente, Moldura, Tela};
use crate::trancar;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::SystemTime;

pub enum Evento {
    Corrente(Corrente),
    Zoom(f64, bool),
    Aberta(Ficha),
    Falhou(u64, Falha),
    /// A placa de vídeo não pôde ser usada.
    SemTela(String),
}

/// O que se sabe da foto depois de abri-la.
#[derive(Clone, Copy, Debug)]
pub struct Ficha {
    pub id: u64,
    pub natural: (u32, u32),
    pub orientacao: Orientacao,
    pub tipo: Tipo,
    pub bytes: u64,
}

/// Muda se o arquivo for regravado ou a janela mudar de tamanho.
#[derive(Clone, PartialEq)]
struct Chave {
    caminho: PathBuf,
    modificada: Option<SystemTime>,
    caixa: (u32, u32),
}

impl Chave {
    fn nova(caminho: &Path, caixa: (u32, u32)) -> Self {
        Self {
            caminho: caminho.to_path_buf(),
            modificada: std::fs::metadata(caminho).and_then(|m| m.modified()).ok(),
            caixa,
        }
    }
}

#[derive(Default)]
struct Fila {
    atual: Option<(u64, PathBuf)>,
    detalhe: Option<(u64, Regiao, f64)>,
    vizinha: Option<PathBuf>,
    /// A foto na tela, de onde vêm os detalhes.
    aberta: Option<(u64, PathBuf)>,
    acabou: bool,
}

pub struct Visor {
    tela: Arc<Tela>,
    fila: Arc<(Mutex<Fila>, Condvar)>,
    animacao: Arc<Mutex<Option<Animacao>>>,
    pausado: Arc<AtomicBool>,
}

impl Drop for Visor {
    fn drop(&mut self) {
        trancar(&self.fila.0).acabou = true;
        self.fila.1.notify_one();
        *trancar(&self.animacao) = None;
    }
}

impl Visor {
    pub fn novo(fundo: [f32; 3], avisar: impl Fn(Evento) + Send + Sync + 'static) -> Self {
        let avisar = Arc::new(avisar);
        let fila = Arc::new((Mutex::new(Fila::default()), Condvar::new()));
        let (dela, avisa) = (Arc::clone(&fila), Arc::clone(&avisar));
        let tela = Arc::new(Tela::nova(fundo, move |a| match a {
            Aviso::Corrente(c) => avisa(Evento::Corrente(c)),
            Aviso::Zoom(z, a) => avisa(Evento::Zoom(z, a)),
            Aviso::Falha(m) => avisa(Evento::SemTela(m)),
            Aviso::Precisa(id, r, e) => {
                trancar(&dela.0).detalhe = Some((id, r, e));
                dela.1.notify_one();
            }
        }));
        let v = Self {
            tela,
            fila,
            animacao: Arc::default(),
            pausado: Arc::default(),
        };
        let leitor = Leitor {
            tela: Arc::clone(&v.tela),
            fila: Arc::clone(&v.fila),
            animacao: Arc::clone(&v.animacao),
            pausado: Arc::clone(&v.pausado),
            pronta: None,
        };
        // Sem a thread nada abre, mas o Windows só a nega quando já está sem memória.
        _ = std::thread::Builder::new()
            .name("leitura".into())
            .spawn(move || leitor.trabalhar(&*avisar));
        v
    }

    pub fn tela(&self) -> &Tela {
        &self.tela
    }

    pub fn abrir(&self, id: u64, caminho: PathBuf, vizinha: Option<PathBuf>) {
        let mut f = trancar(&self.fila.0);
        f.atual = Some((id, caminho));
        f.detalhe = None;
        f.vizinha = vizinha;
        self.fila.1.notify_one();
    }

    /// Janela minimizada: animações param.
    pub fn pausar(&self, sim: bool) {
        self.pausado.store(sim, Relaxed);
    }

    pub fn parar_animacao(&self) {
        *trancar(&self.animacao) = None;
    }

    pub fn recorte(&self, q: Option<Quadro>, m: Moldura) {
        self.tela.recorte(q, m);
    }
}

struct Leitor {
    tela: Arc<Tela>,
    fila: Arc<(Mutex<Fila>, Condvar)>,
    animacao: Arc<Mutex<Option<Animacao>>>,
    pausado: Arc<AtomicBool>,
    /// A próxima foto, já lida.
    pronta: Option<(Chave, Aberta)>,
}

enum Tarefa {
    Atual(u64, PathBuf),
    Detalhe(u64, PathBuf, Regiao, f64),
    Vizinha(PathBuf),
}

impl Leitor {
    fn proxima(&self) -> Option<Tarefa> {
        let mut f = trancar(&self.fila.0);
        loop {
            if f.acabou {
                return None;
            }
            if let Some((id, c)) = f.atual.take() {
                f.aberta = Some((id, c.clone()));
                return Some(Tarefa::Atual(id, c));
            }
            if let Some((id, r, e)) = f.detalhe.take() {
                if let Some((_, c)) = f.aberta.as_ref().filter(|a| a.0 == id) {
                    return Some(Tarefa::Detalhe(id, c.clone(), r, e));
                }
                continue;
            }
            if let Some(c) = f.vizinha.take() {
                return Some(Tarefa::Vizinha(c));
            }
            f = self.fila.1.wait(f).unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn passou(&self) -> bool {
        let f = trancar(&self.fila.0);
        f.acabou || f.atual.is_some()
    }

    fn trabalhar(mut self, avisar: &dyn Fn(Evento)) {
        while let Some(t) = self.proxima() {
            let caixa = self.tela.tamanho();
            match t {
                Tarefa::Atual(id, c) => {
                    *trancar(&self.animacao) = None;
                    let chave = Chave::nova(&c, caixa);
                    let lida = match self.pronta.take() {
                        Some((k, a)) if k == chave => Ok(a),
                        _ => ler(&c, caixa),
                    };
                    if self.passou() {
                        continue;
                    }
                    match lida {
                        Ok(a) => self.mostrar(id, c, a, avisar),
                        Err(e) => {
                            self.tela.limpar();
                            avisar(Evento::Falhou(id, e));
                        }
                    }
                }
                Tarefa::Detalhe(id, c, r, e) => {
                    let lido = proteger(|| decod::pedaco(&c, r, e));
                    if let Ok(i) = lido
                        && !self.passou()
                    {
                        self.tela.detalhar(id, r, i);
                    }
                }
                Tarefa::Vizinha(c) => {
                    let chave = Chave::nova(&c, caixa);
                    if self.pronta.as_ref().is_none_or(|p| p.0 != chave) {
                        self.pronta = None;
                        self.pronta = ler(&c, caixa).ok().map(|a| (chave, a));
                    }
                }
            }
        }
    }

    fn mostrar(&self, id: u64, caminho: PathBuf, a: Aberta, avisar: &dyn Fn(Evento)) {
        let ficha = Ficha {
            id,
            natural: a.natural,
            orientacao: a.orientacao,
            tipo: a.tipo,
            bytes: std::fs::metadata(&caminho).map_or(0, |m| m.len()),
        };
        self.tela
            .mostrar(id, Arc::new(a.imagem), a.natural, a.orientacao, a.vetorial);
        avisar(Evento::Aberta(ficha));
        let (tela, pausado) = (Arc::downgrade(&self.tela), Arc::clone(&self.pausado));
        *trancar(&self.animacao) = animacao::tocar(
            caminho,
            a.tipo,
            move || pausado.load(Relaxed),
            move |i| {
                if let Some(t) = tela.upgrade() {
                    t.trocar(id, i);
                }
            },
        );
    }
}

fn ler(c: &Path, caixa: (u32, u32)) -> decod::Resultado<Aberta> {
    proteger(|| decod::abrir(c, Some(caixa)))
}

/// Um arquivo estragado pode quebrar um decodificador; o app segue e mostra o erro.
pub fn proteger<T>(f: impl FnOnce() -> decod::Resultado<T>) -> decod::Resultado<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err(Falha::Formato("o arquivo parece danificado".into())))
}

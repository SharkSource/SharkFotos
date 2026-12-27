//! As fotos das pastas do usuário: varredura, índice em disco e a ordem por data.

use crate::decod::e_foto;
use crate::{dados, propriedades};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::HashMap;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Ainda não foi lida.
const NAO_LIDA: i64 = i64::MIN;
/// Foi lida e não diz quando foi tirada.
const SEM_DATA: i64 = i64::MIN + 1;

const OCULTA: u32 = 0x2;
const DO_SISTEMA: u32 = 0x4;
/// Só na nuvem: ler o conteúdo baixaria a foto.
const NA_NUVEM: u32 = 0x1000 | 0x4_0000 | 0x40_0000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    #[serde(skip)]
    pasta: u32,
    pub nome: Box<str>,
    pub bytes: u64,
    /// Segundos desde 1970.
    pub modificada: i64,
    tirada: i64,
    /// Em pé; zero quando não se sabe.
    pub largura: u32,
    pub altura: u32,
}

impl Item {
    /// Quando foi tirada ou, sem essa informação, modificada.
    pub fn momento(&self) -> i64 {
        if self.tirada > SEM_DATA {
            self.tirada
        } else {
            self.modificada
        }
    }

    /// Largura sobre a altura, dentro do que fica bem em uma grade.
    pub fn proporcao(&self) -> f64 {
        if self.largura == 0 || self.altura == 0 {
            return 4.0 / 3.0;
        }
        (f64::from(self.largura) / f64::from(self.altura)).clamp(0.5, 2.6)
    }
}

/// Da mais nova para a mais antiga.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Acervo {
    pastas: Vec<PathBuf>,
    pub itens: Vec<Item>,
}

fn arquivo() -> PathBuf {
    dados::pasta().join("indice.json")
}

pub fn na_nuvem(m: &fs::Metadata) -> bool {
    m.file_attributes() & NA_NUVEM != 0
}

impl Acervo {
    pub fn caminho(&self, i: usize) -> PathBuf {
        let f = &self.itens[i];
        self.pastas[f.pasta as usize].join(&*f.nome)
    }

    /// Pastas que têm fotos, com a quantidade e a foto mais nova de cada uma.
    pub fn pastas(&self) -> Vec<(PathBuf, usize, usize)> {
        let mut v: Vec<(usize, usize)> = vec![(0, 0); self.pastas.len()];
        for (i, f) in self.itens.iter().enumerate() {
            let p = &mut v[f.pasta as usize];
            if p.0 == 0 {
                p.1 = i;
            }
            p.0 += 1;
        }
        let mut v: Vec<_> = self
            .pastas
            .iter()
            .zip(v)
            .filter(|(_, (n, _))| *n > 0)
            .map(|(p, (n, i))| (p.clone(), n, i))
            .collect();
        v.sort_by_key(|p| p.0.to_string_lossy().to_lowercase());
        v
    }

    pub fn da_pasta(&self, pasta: &Path) -> Vec<u32> {
        let Some(p) = self.pastas.iter().position(|p| p == pasta) else {
            return Vec::new();
        };
        (0..self.itens.len() as u32)
            .filter(|&i| self.itens[i as usize].pasta as usize == p)
            .collect()
    }

    /// Fotos cujo nome ou pasta contém todas as palavras.
    pub fn procurar(&self, texto: &str) -> Vec<u32> {
        let palavras: Vec<String> = texto.split_whitespace().map(simplificar).collect();
        let pastas: Vec<String> = self.pastas.iter().map(|p| simplificar(&p.to_string_lossy())).collect();
        (0..self.itens.len() as u32)
            .filter(|&i| {
                let f = &self.itens[i as usize];
                let nome = simplificar(&f.nome);
                palavras
                    .iter()
                    .all(|p| nome.contains(p.as_str()) || pastas[f.pasta as usize].contains(p.as_str()))
            })
            .collect()
    }

    fn ordenar(&mut self) {
        self.itens
            .sort_by(|a, b| (Reverse(a.momento()), &a.nome).cmp(&(Reverse(b.momento()), &b.nome)));
    }

    /// O índice da última vez, para mostrar algo antes de varrer os discos.
    pub fn guardado() -> Self {
        let lido = fs::read(arquivo()).ok();
        let grupos: Vec<(PathBuf, Vec<Item>)> = lido.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut a = Self::default();
        for (p, itens) in grupos {
            let pasta = a.pastas.len() as u32;
            a.pastas.push(p);
            a.itens.extend(itens.into_iter().map(|i| Item { pasta, ..i }));
        }
        a.ordenar();
        a
    }

    pub fn guardar(&self) {
        let mut grupos: Vec<(&Path, Vec<&Item>)> = self.pastas.iter().map(|p| (p.as_path(), Vec::new())).collect();
        for i in &self.itens {
            grupos[i.pasta as usize].1.push(i);
        }
        // O índice é só um atalho: sem ele, tudo é lido de novo.
        if let Ok(b) = serde_json::to_vec(&grupos) {
            _ = dados::gravar(&arquivo(), &b);
        }
    }

    /// Procura as fotos nas pastas. O que não mudou aproveita o que já se sabia.
    pub fn varrer(raizes: &[PathBuf], antes: &Self) -> Self {
        let mut conhecidos: HashMap<&Path, HashMap<&str, &Item>> = HashMap::new();
        for i in &antes.itens {
            conhecidos
                .entry(&antes.pastas[i.pasta as usize])
                .or_default()
                .insert(&i.nome, i);
        }
        let mut novo = Self::default();
        let mut fila: Vec<PathBuf> = Vec::new();
        for r in raizes {
            // Uma pasta dentro de outra já escolhida apareceria duas vezes.
            if !raizes.iter().any(|o| o != r && r.starts_with(o)) && !fila.contains(r) {
                fila.push(r.clone());
            }
        }
        while let Some(p) = fila.pop() {
            let Ok(conteudo) = fs::read_dir(&p) else { continue };
            let dela = conhecidos.get(p.as_path());
            let pasta = novo.pastas.len() as u32;
            let quantas = novo.itens.len();
            for e in conteudo.flatten() {
                // No Windows, estes dados já vêm na listagem, sem abrir o arquivo.
                let Ok(m) = e.metadata() else { continue };
                if m.file_attributes() & (OCULTA | DO_SISTEMA) != 0 || m.is_symlink() {
                    continue;
                }
                let caminho = e.path();
                if m.is_dir() {
                    fila.push(caminho);
                    continue;
                }
                let nome = e.file_name();
                let Some(nome) = nome.to_str().filter(|_| e_foto(&caminho)) else {
                    continue;
                };
                let (bytes, modificada) = (m.len(), modificacao(&m));
                let igual = dela
                    .and_then(|d| d.get(nome))
                    .filter(|i| i.bytes == bytes && i.modificada == modificada);
                novo.itens.push(match igual {
                    Some(i) => Item { pasta, ..(*i).clone() },
                    None => Item {
                        pasta,
                        nome: nome.into(),
                        bytes,
                        modificada,
                        tirada: if na_nuvem(&m) { SEM_DATA } else { NAO_LIDA },
                        largura: 0,
                        altura: 0,
                    },
                });
            }
            if novo.itens.len() > quantas {
                novo.pastas.push(p);
            }
        }
        novo.ordenar();
        novo
    }

    /// Lê a data e o tamanho das fotos novas. `aviso` recebe o acervo já reordenado de tempos em tempos e
    /// devolve `false` para parar.
    pub fn completar(&mut self, aviso: &mut dyn FnMut(&Self) -> bool) {
        // Reordenar no meio mudaria os números: primeiro se anota quem falta.
        let faltam: Vec<(PathBuf, u32, Box<str>)> = (0..self.itens.len())
            .filter(|&i| self.itens[i].tirada == NAO_LIDA)
            .map(|i| (self.caminho(i), self.itens[i].pasta, self.itens[i].nome.clone()))
            .collect();
        let mut lidas: HashMap<(u32, Box<str>), Item> = HashMap::new();
        let mut quando = Instant::now();
        let total = faltam.len();
        for (n, (caminho, pasta, nome)) in faltam.into_iter().enumerate() {
            let (tirada, tamanho) = propriedades::resumo(&caminho);
            let (largura, altura) = tamanho.unwrap_or_default();
            lidas.insert(
                (pasta, nome.clone()),
                Item {
                    pasta,
                    nome,
                    bytes: 0,
                    modificada: 0,
                    tirada: tirada.unwrap_or(SEM_DATA),
                    largura,
                    altura,
                },
            );
            if n + 1 == total || quando.elapsed() > Duration::from_secs(3) {
                for i in &mut self.itens {
                    if i.tirada == NAO_LIDA
                        && let Some(l) = lidas.remove(&(i.pasta, i.nome.clone()))
                    {
                        (i.tirada, i.largura, i.altura) = (l.tirada, l.largura, l.altura);
                    }
                }
                lidas.clear();
                self.ordenar();
                if !aviso(self) {
                    return;
                }
                quando = Instant::now();
            }
        }
    }
}

pub fn modificacao(m: &fs::Metadata) -> i64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64)
}

/// Minúsculas e sem acentos.
fn simplificar(t: &str) -> String {
    t.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

/// As fotos da mesma pasta, na ordem do Explorador: `foto2` antes de `foto10`.
pub fn vizinhas(caminho: &Path) -> Vec<PathBuf> {
    let pasta = caminho.parent().unwrap_or(Path::new("."));
    let mut v: Vec<PathBuf> = fs::read_dir(pasta)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| e_foto(p))
        .collect();
    // A pedida entra mesmo com uma extensão que o app não conhece.
    if !v.iter().any(|p| p == caminho) {
        v.push(caminho.to_path_buf());
    }
    v.sort_by_cached_key(|p| ordem(p));
    v
}

/// A extensão só desempata.
fn ordem(p: &Path) -> (Vec<(u128, String)>, String) {
    let parte = |t: Option<&std::ffi::OsStr>| t.unwrap_or_default().to_string_lossy().into_owned();
    (natural(&parte(p.file_stem())), parte(p.extension()))
}

/// Chave em que os números valem pelo tamanho, e não pela escrita.
fn natural(nome: &str) -> Vec<(u128, String)> {
    let nome = simplificar(nome);
    let mut v = Vec::new();
    let mut resto = nome.as_str();
    while !resto.is_empty() {
        let texto = resto.find(|c: char| c.is_ascii_digit()).unwrap_or(resto.len());
        let (t, r) = resto.split_at(texto);
        let numero = r.find(|c: char| !c.is_ascii_digit()).unwrap_or(r.len());
        let (n, r) = r.split_at(numero);
        // Texto antes de número: "a" < "a1" < "b".
        if !t.is_empty() {
            v.push((u128::MAX, t.to_string()));
        }
        if !n.is_empty() {
            v.push((n.parse().unwrap_or(u128::MAX - 1), n.to_string()));
        }
        resto = r;
    }
    v
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pasta_de_teste(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("sharkfotos-{nome}-{}", std::process::id()));
        _ = fs::remove_dir_all(&p);
        fs::create_dir_all(p.join("dentro")).unwrap();
        p
    }

    #[test]
    fn varredura_aproveita_o_que_sabe() {
        let p = pasta_de_teste("varredura");
        for n in ["a.jpg", "nota.txt", "dentro/B.PNG"] {
            fs::write(p.join(n), b"x").unwrap();
        }
        let mut a = Acervo::varrer(&[p.clone(), p.join("dentro")], &Acervo::default());
        let mut nomes: Vec<&str> = a.itens.iter().map(|i| &*i.nome).collect();
        nomes.sort_unstable();
        assert_eq!(nomes, ["B.PNG", "a.jpg"]);
        let mut avisos = 0;
        a.completar(&mut |_| {
            avisos += 1;
            true
        });
        assert_eq!(avisos, 1);
        assert!(a.itens.iter().all(|i| i.tirada == SEM_DATA));

        // Só a que mudou precisa ser lida de novo.
        fs::write(p.join("a.jpg"), b"xyz").unwrap();
        let b = Acervo::varrer(std::slice::from_ref(&p), &a);
        let falta: Vec<&str> = b
            .itens
            .iter()
            .filter(|i| i.tirada == NAO_LIDA)
            .map(|i| &*i.nome)
            .collect();
        assert_eq!(falta, ["a.jpg"]);
        assert_eq!(b.pastas().len(), 2);
        assert_eq!(b.da_pasta(&p).len(), 1);
        assert_eq!(b.procurar("DENTRO b").len(), 1);
        fs::remove_dir_all(p).unwrap();
    }

    #[test]
    fn ordem_do_explorador() {
        let mut v = [
            "foto10.jpg",
            "Foto2.jpg",
            "foto.jpg",
            "álbum.jpg",
            "foto1.jpg",
            "10.jpg",
            "9.jpg",
        ];
        v.sort_by_cached_key(|n| ordem(Path::new(n)));
        assert_eq!(
            v,
            [
                "9.jpg",
                "10.jpg",
                "álbum.jpg",
                "foto.jpg",
                "foto1.jpg",
                "Foto2.jpg",
                "foto10.jpg"
            ]
        );
    }
}

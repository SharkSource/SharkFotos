<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/sharkfotos-nome-escuro.svg">
    <img src="assets/sharkfotos-nome.svg" width="462" alt="SharkFotos">
  </picture>
</h1>

Galeria, visualizador e editor de fotos para Windows 11, em Rust e WinUI 3, no desenho do Fotos da Microsoft e com
foco em gastar pouca memória, processador e placa de vídeo.

Tudo acontece no computador: **sem IA, sem nuvem e sem compartilhamento**. A internet só é usada para o app se
atualizar.

**[Baixar a versão mais recente](https://github.com/SharkSource/SharkFotos/releases/latest)**

## Instalar

- **`sharkfotos-…-instalador.exe`** (recomendado): instala só para o seu usuário, sem administrador. Para remover, use
  *Aplicativos instalados*, nas Configurações do Windows.
- **`sharkfotos-…-x64.zip`**: sem instalação. Extraia tudo em uma pasta e abra o `SharkFotos.exe`.

Requer o Windows 11 de 64 bits. O programa não tem assinatura digital, então o Windows pode exibir um aviso na primeira
vez. As somas SHA-256 acompanham cada versão.

O app se atualiza sozinho: procura a versão nova no GitHub uma vez por dia, confere a soma do que baixou e instala
quando está fechado. Dá para desligar em *Configurações*. A cópia do zip não se atualiza sozinha; lá, o botão *Procurar
atualização* abre a página de download.

Para abrir as fotos com ele, use *Configurações › Abrir as fotos com o SharkFotos*.

## O que faz

- **Galeria** por mês, pastas, favoritos, busca por nome e pasta, seleção de várias fotos e quatro tamanhos de miniatura.
- **Visualizador** com zoom nítido de fotos grandes, tira de miniaturas, tela cheia, apresentação de slides e painel de
  informações com histograma. Muda a data e a hora, renomeia, redimensiona, salva em outro formato, imprime, copia e usa a foto no plano de
  fundo ou na tela de bloqueio.
- **Edição**: endireitar, girar, inverter, recortar em 15 proporções, dez ajustes de luz e cor, 16 filtros, caneta e
  marca-texto (à mão livre, linhas e setas) e borracha, com comparar, desfazer e refazer. Salva por cima ou como cópia.
- **Formatos**: JPEG, PNG, GIF, WebP e APNG (animados), HEIC, AVIF, JPEG XL, JPEG 2000, TIFF, BMP, ICO, SVG, PSD, RAW das
  câmeras e outros. A lista completa está em `EXTENSOES`, em `src/decod/tipo.rs`.

## Limites

- TIFF mostra só a primeira página, e JPEG XL animado fica parado.
- Fotos RAW abrem pela prévia que a câmera grava dentro do arquivo.
- Não abre vídeos.
- A data só pode ser mudada em JPEG, PNG, TIFF, HEIC e AVIF, os formatos em que o Windows a guarda.

## Atalhos

| Tecla | Efeito |
| --- | --- |
| `←` `→` | Foto anterior e seguinte |
| Roda do mouse, `+` `-` | Amplia e reduz |
| `Ctrl+0` `Ctrl+1` | Ajusta à janela e mostra no tamanho real |
| `F` `I` | Película fotográfica e informações |
| `F5` `F11` | Apresentação de slides e tela inteira |
| `Ctrl+E` `Ctrl+R` | Edita e gira |
| `Ctrl+S` `Ctrl+C` `Ctrl+P` | Salva como, copia e imprime |
| `Ctrl+D` `F2` `Delete` | Favorita, renomeia e exclui |
| `Esc` | Volta ou fecha |

## Privacidade

Favoritos, configurações, o índice da galeria e miniaturas ficam só no seu computador, em `%LOCALAPPDATA%\SharkFotos`.
O app só acessa a internet para se atualizar: pergunta ao GitHub qual é a versão mais recente e baixa o instalador. Nada
sobre você ou suas fotos é enviado, e dá para desligar em *Configurações*. Fotos que estão só na nuvem do OneDrive não
são baixadas para a galeria.

## Compilar

Com o [Rust](https://rustup.rs) e as ferramentas de C++ do Visual Studio:

```powershell
cargo run --release --bin SharkFotos   # exige o Windows App Runtime instalado
cargo test
./ferramentas/empacotar.ps1            # zip e instalador em target\pacotes
```

Para testar sem tocar nos seus dados, aponte `SHARKFOTOS_DADOS` para outra pasta. Uma tag `vX.Y.Z` igual à versão do
`Cargo.toml` gera e publica a versão.

## Licença

[PolyForm Noncommercial 1.0.0](LICENSE.md): uso, cópia e mudanças livres para fins não comerciais. As bibliotecas usadas
têm as próprias licenças, que acompanham cada versão; as de `vendor` têm as mudanças anotadas em `MUDANCAS.md`.

O SharkFotos não tem vínculo com a Microsoft.

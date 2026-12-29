# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

SharkFotos é um clone do Fotos do Windows em Rust e WinUI 3 (`windows-reactor`). A prioridade é gastar pouca memória,
CPU e GPU e abrir todo tipo de foto.

**Fora do projeto, por decisão do dono:** IA, serviços externos (nuvem, mapas, busca visual) e opções de
compartilhar ou "postar em", inclusive proporções de recorte com nome de rede social.

## Comandos

```
cargo check --bin SharkFotos                     # o jeito rápido de conferir a interface
cargo build --bin SharkFotos                     # falha com "Acesso negado" se o app estiver aberto
cargo test --lib                                 # todos os testes ficam na biblioteca
cargo test --lib previa_igual_ao_gravado         # um teste só
cargo clippy --all-targets -- -D warnings
cargo fmt
cargo build --release --bin SharkFotos           # LTO completo: leva alguns minutos
cargo run --example icone                        # refaz os PNG e o ICO; até 32 px usa assets/sharkfotos-mini.svg
cargo run --example abrir -- <arquivos>          # abre fotos pelo caminho do app e só pelos decodificadores em Rust
```

Publicar: uma tag `vX.Y.Z` igual à versão do `Cargo.toml` roda `.github/workflows/publicar.yml`, que empacota
(`ferramentas/empacotar.ps1`), testa o instalador e cria a versão no GitHub.

Para rodar o app sem tocar nos dados do usuário, defina `SHARKFOTOS_DADOS` com outra pasta (o normal é
`%LOCALAPPDATA%\SharkFotos`). O primeiro argumento é uma foto a abrir direto no visualizador.

## Arquitetura

Duas partes: a biblioteca `nucleo` (`src/lib.rs`), sem nada de WinUI e onde estão os testes, e o executável
(`src/main.rs`, `src/sistema.rs`, `src/roda.rs` e `src/ui/`).

**Decodificação (`src/decod/`)**. `abrir(caminho, caixa)` já devolve a imagem no tamanho da tela. O WIC vem primeiro,
porque reduz enquanto lê; os decodificadores em Rust entram no que ele não conhece. O tipo sai do conteúdo, não da
extensão. A imagem vem como está no arquivo e o giro vai à parte, em `Orientacao` (espelha, depois gira). `Imagem` é
sempre BGRA de 8 bits, sRGB, com a cor multiplicada pela transparência.

**Foto aberta**. `visor.rs` tem uma thread que lê por prioridade (foto pedida, detalhe do zoom, vizinha) e entrega a
`tela.rs`, cuja thread desenha com Direct2D em uma swapchain e **dorme quando nada muda**. Ampliar além da imagem lida
gera `Aviso::Precisa`, e só o pedaço à vista é relido em maior resolução. Arrastar não passa pela interface: `Toque`, em
`ui/visualizador.rs`, fala direto com a `Tela`.

Como a foto se ajusta à janela é a `Regra` de `vista.rs` (aumentar as pequenas, reduzir além do ajuste, folga do
recorte); na interface, só `regrar()` a muda. As alças do recorte são desenhadas pela `Tela` (`Moldura`).

**Edição (`edicao.rs`, `desenho.rs`)**. A prévia e o arquivo gravado usam a mesma função (`sem_corte`), e um teste cobra
que sejam iguais nas oito orientações. Recorte e traços ficam em pontos da foto em pé, já girada e endireitada. Na
interface, só uma prévia é feita por vez (`ocupada`/`pendente` em `ui/editor.rs`).

**Gravação**. Sempre em um rascunho ao lado da foto, trocado no fim; cópias nunca escrevem por cima de outro arquivo.
`giro.rs` grava o giro de JPEG e TIFF só nos metadados, sem recomprimir, e `propriedades::gravar_data` faz o mesmo com a
data. Giros e datas passam pela mesma fila (`gravar_giros`), porque os dois trocam o arquivo. Os outros
formatos não guardam o giro. "Salvar
como" e "Redimensionar" usam `arquivo::exportar`; no formato original e sem mudar o tamanho, é uma cópia do arquivo.

**Impressão (`src/impressao.rs`, `src/papel.rs`)**. É a tela de impressão do Windows 11 (`PrintManager`), como no Fotos, e
não o assistente antigo. O app desenha a página com Direct2D, e por isso todo formato que abre também imprime. O lugar da
foto na folha está em `papel.rs`, com medidas tiradas do Fotos nos testes.

**Galeria**. `acervo.rs` varre as pastas, com índice em disco e ordem por data; `grade.rs` reparte as fotos em linhas;
`miniaturas.rs` usa o cache de miniaturas do Windows e só cria as próprias quando ele não tem. Arquivos que estão só na
nuvem não podem ser lidos, para não serem baixados (`na_nuvem`).

**Interface (`ui/mod.rs`)**. Um componente, `Janela`, com `Message` (eventos) e `Acao` (o que o usuário pede). A moldura da
galeria fica em cache até `versao` mudar: uma mensagem que só mexe com a foto aberta precisa entrar em `so_do_visor`, no
`update`. Aberto por um arquivo, o app nem carrega a galeria,
e Esc fecha a janela (`galeria_pedida`).

**Desenho.** As medidas, os textos e a ordem dos menus seguem o Fotos do Windows, comparados em uma janela de 1440×765.
Ícones que a Segoe Fluent Icons não tem ficam em `ui/tracado.rs`, como traçados de 16×16.

**Atualização (`src/atualizacao.rs`)**. A única coisa que usa a rede, também por decisão do dono. Uma vez por dia o app abre
outro processo dele mesmo (`--atualizar`), sem janela, que baixa o instalador do GitHub, confere a soma e espera o app
fechar para instalar. O instalador e o app conversam por arquivos na pasta `atualizacao` (`instalando`, `reabrir`). O
arquivo é o mesmo em todos os SharkApps, menos a parte "Deste app": uma correção vale para os seis.

## Cuidados

- Duas janelas podem estar abertas, e o arquivo de dados é um só: mude-o sempre por `Dados::mudar`, que lê de novo o que
  a outra gravou.
- Controles avisam também quando é o app que muda o valor (`Slider`, `ToggleSwitch`, `NumberBox`): compare com o valor
  atual antes de agir.
- `.menu()` e `.tooltip()` vêm por último na cadeia, porque devolvem `View`.
- O `windows-reactor` não tem evento de roda do mouse, e no WinUI 3 ela não passa pela fila de mensagens (ganchos não a
  veem). `src/roda.rs` segue o evento nativo `PointerWheelChanged`, com as posições dos métodos tiradas dos `.winmd`.
- Teste a interface com movimento de mouse injetado em coordenadas absolutas (`SendInput`): com `SetCursorPos`, o WinUI
  não avisa que o mouse se mexeu.
- A película é um `ScrollView` que só cria as miniaturas perto da área à vista; a roda do mouse sobre ela é tratada em
  `Message::RolarTira`, porque uma área que só rola na horizontal não usa a roda.
- A primeira medida da área da foto pode ser 0×0. Nada é lido antes de uma medida válida (`medido`).
- Um clique na barra de título tira o teclado dos controles, e o Windows não avisa quando o botão é solto: `sistema.rs`
  devolve o foco ao fim de `WM_NCLBUTTONDOWN`.
- `vendor/windows-reactor` é uma cópia com ícones, atalhos, submenus e segunda linha nos menus, o menu do botão direito em
  `Border` e as rodas de data e hora (`request_pick_date`, `request_pick_time`);
  veja `MUDANCAS.md` lá dentro.
- `vendor/avif-decode` é uma cópia com o assembly desligado, para não exigir o NASM; veja `MUDANCAS.md` lá dentro.

## Convenções

Nomes, comentários e textos em português. Comentários dizem o porquê. Todo `unsafe` tem `// SAFETY:` ou está coberto pela
nota no topo do arquivo.

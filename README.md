<div align="center">

# TexFlow

**Editor de texturas rápido, leve e de código aberto.**
*A fast, lightweight, open-source texture editor.*

Feito em Rust · um único executável · sem instalar nada

</div>

---

TexFlow é para quem mexe com texturas de jogos e 3D e quer resolver as coisas rápido: montar um atlas, deixar uma textura seamless, tirar o fundo de um ícone, separar ou juntar canais, sem abrir um editor pesado.

## Recursos

| | Recurso | Como usar |
|---|---|---|
| 🗂️ | **Abas** | Vários documentos abertos ao mesmo tempo (`Ctrl+Tab` alterna, `Ctrl+W` fecha) |
| 🧱 | **Camadas** | Visibilidade, opacidade, travar, reordenar, duplicar, mesclar, renomear (duplo clique). Seleção de várias com `Shift+clique` ou arrastando um retângulo no vazio |
| 🎭 | **Máscaras de camada** | Escondem partes da camada sem apagar pixels. Miniatura na lista, contorno vermelho no canvas; pinte com o pincel (mostra) e a borracha (esconde) |
| 🎛️ | **Ajustes não destrutivos** | Vários ajustes por camada, cada um com a sua máscara: ex. num atlas de vegetação, um tom para cada árvore. Com o ajuste aberto, cada seleção (retângulo ou laço) é **somada à máscara** dele (`Alt` subtrai), como no Photoshop. Os botões do ajuste aberto (pintar máscara, na seleção, inverter, camada toda, mesclar) também aparecem na **barra de cima**, ao lado da Grade; com uma seleção ativa, ali aparecem "Novo ajuste" e "Máscara". Dá para editar, esconder, pintar a máscara ou mesclar depois |
| 🔺 | **Laço poligonal** (`L`) | Clique os pontos em volta da área (ou arraste à mão livre); feche no 1º ponto, com duplo clique ou `Enter` |
| 📐 | **Transformar** (`Ctrl+T`) | Alças nos cantos e lados: `Shift` mantém a proporção, `Ctrl`/`Alt` escala do centro; arraste perto da caixa, por fora, para girar (`Shift` = 15°). Também por valores (L, A, %, ângulo). **Bolinha** acima da caixa para girar. **Duplo clique** numa imagem (com Mover) abre o Transformar; duplo clique dentro da caixa aplica. Clicar na imagem de outra camada troca para ela. **Esticar** ou **Recortar**: no modo recortar, mudar o tamanho corta ou aumenta a área sem deformar a imagem |
| 🧲 | **Modo snap** | Ao mover e ao redimensionar (também no Transformar), as imagens grudam nas bordas umas das outras e da tela; uma **linha laranja** mostra o encaixe |
| #️⃣ | **Grade** (`Ctrl+'`) | Grade de referência em colunas × linhas ou em quadrados de N px; com "Encaixar na grade", mover e redimensionar grudam nas linhas |
| 🚧 | **Sem sobreposição** | As imagens não atravessam umas às outras ao arrastar; um **cadeado vermelho** mostra onde travou |
| 🔲 | **Organizar como atlas** | Compacto (MaxRects), **faixas horizontais** (trim sheet), **faixas verticais** ou **grade**. Pode preencher a faixa repetindo a textura (reduzida para caber N vezes) ou esticando, e usar só as camadas selecionadas |
| 🔂 | **Repetir / clonar** | Repete a camada ao lado, embaixo ou nos dois sentidos, até encher a tela (para os dois lados, sem tirar o original do lugar) ou N vezes |
| 📏 | **Redimensionar, girar e espelhar** | Imagem inteira ou camadas selecionadas |
| ♾️ | **Criador de seamless** | Torna a camada (ou só a área selecionada) repetível na horizontal, na vertical ou nos dois sentidos, com prévia repetida. Bom para trim sheets: selecione uma faixa de cada vez |
| 🔁 | **Prévia repetida** | Mostra o documento em 3×3 no canvas para conferir as emendas (`Shift+T`) |
| 🪟 | **Layout ajustável** | Janela sem barra do Windows (botões no tema do app). O painel de camadas fica à direita, à esquerda ou flutuante: arraste pela alça ⠿ e solte numa borda para encaixar. Divisória ajustável entre a lista e as propriedades |
| ❔ | **Dicas sob demanda** | Os botões **?** mostram as instruções só quando você precisa |
| 🎚️ | **Sliders finos** | Segure `Shift` ao arrastar para ajuste fino, como no Blender |
| 🏁 | **Fundo da transparência** | Quadriculado escuro, quadriculado claro, preto ou branco; zoom pixelado ou suave |
| 🎚️ | **Ajustes de imagem** | Brilho, contraste, exposição, matiz, saturação, gama, níveis e inverter, com prévia ao vivo. Na camada ativa, em todas as camadas ou só dentro da seleção |
| 🪄 | **Remover fundo por cor** | Ícone branco em fundo preto vira branco com transparência, mantendo as bordas suaves. Tem regulagem, **Suavizar bordas** + **Rigidez** (borda lisa e firme, sem serrilhado) e um modo **não destrutivo** que gera uma máscara |
| 🧪 | **Canais** | Extrai R, G, B, A ou luminância para uma camada (ex.: usar só o alpha). **Empacota** mapas em tons de cinza nos canais RGBA (ex.: ORM) |
| 🖌️ | **Pintura** | Pincel e borracha com tamanho, dureza e fluxo; balde de tinta com tolerância; conta-gotas |
| 🎨 | **Preencher com cor sólida** | Na camada ou só na seleção |
| 📋 | **Copiar e colar** | `Ctrl+C`, `Ctrl+X`, `Ctrl+V`, inclusive imagens copiadas de outros programas |
| 💾 | **Projetos `.texf`** | Guardam camadas, posições, opacidade, máscaras e ajustes |
| 📂 | **Abre** | PNG, JPG, TGA, BMP, TIFF, WebP, DDS, GIF, ICO, HDR, EXR, QOI e **PSD** (com camadas) |
| 📤 | **Exporta** | PNG, JPG (com qualidade), TGA, BMP, TIFF, WebP; o documento inteiro ou só a camada ativa |
| ↩️ | **Desfazer / refazer** | `Ctrl+Z` / `Ctrl+Y` |

Para importar imagens como camadas, basta arrastá-las para a janela. Depois, **Organizar atlas** distribui tudo.

## Atalhos

| Tecla | Ação | Tecla | Ação |
|---|---|---|---|
| `V` | Mover | `Ctrl+N` | Novo documento |
| `T` / `Ctrl+T` | Transformar | `Enter` / `Esc` | Aplicar / cancelar transformação |
| `L` | Laço poligonal | `Backspace` | Desfaz o último ponto do laço |
| `M` | Seleção retangular | `Ctrl+O` | Abrir |
| `B` | Pincel | `Ctrl+Shift+I` | Importar como camadas |
| `E` | Borracha | `Ctrl+S` / `Ctrl+Shift+S` | Salvar / Salvar como |
| `G` | Balde de tinta | `Ctrl+E` / `Ctrl+Shift+E` | Exportar imagem / camada |
| `I` | Conta-gotas | `Ctrl+A` / `Ctrl+D` / `Ctrl+I` | Selecionar tudo / desmarcar / inverter |
| `H` ou `Espaço` | Navegar | `Ctrl+J` | Duplicar camada |
| `[` / `]` | Tamanho do pincel | `Ctrl+0` / `Ctrl+1` | Enquadrar / 100% |
| `X` | Trocar cores | `Del` | Apagar conteúdo |
| `Shift+T` | Prévia repetida | `Shift` ao mover | Travar eixo |
| `Ctrl+'` | Mostrar / esconder a grade | `Shift` / `Alt` ao selecionar | Somar / subtrair da seleção ou da máscara |

Roda do mouse dá zoom e o botão do meio arrasta a tela. Se a janela for estreita, a roda em cima da barra de opções a rola para o lado.

## Formato `.texf`

Um `.texf` é um ZIP comum, fácil de inspecionar e de ler em outras ferramentas:

```
manifest.json      tamanho do documento e lista de camadas (nome, posição, opacidade, …)
layers/<n>.png     pixels de cada camada
masks/<n>.png      máscaras, quando existirem
adjustments/<n>_<m>.png  máscaras dos ajustes não destrutivos
thumbnail.png      miniatura do documento
```

## Compilar

Requer [Rust](https://rustup.rs) 1.88 ou mais novo.

```sh
git clone https://github.com/Johnny360/TexFlow
cd TexFlow
cargo run --release
```

O executável fica em `target/release/texflow(.exe)`. Também dá para abrir arquivos direto: `texflow textura.png projeto.texf`.

```sh
cargo test   # testes das operações de imagem
```

## Arquitetura

```
src/
  main.rs        janela (eframe)
  app.rs         estado, menus, atalhos, arquivos
  canvas.rs      desenho na GPU (uma textura por camada) e ferramentas
  panels.rs      abas, barra de ferramentas, camadas, status
  dialogs.rs     novo documento, ajustes, remover fundo, seamless, canais, atlas
  doc.rs         documento, camadas, seleção, desfazer/refazer, composição
  io.rs          abrir/salvar/exportar, PSD e .texf
  theme.rs       visual
  widgets.rs     slider com ajuste fino (Shift) e botão de ajuda "?"
  ops/           operações de imagem sem UI (testáveis): adjust, alpha, atlas, channels, paint, seamless, transform
```

Bibliotecas principais: [egui/eframe](https://github.com/emilk/egui) (interface), [image](https://github.com/image-rs/image) (formatos), [psd](https://github.com/chinedufn/psd), [rayon](https://github.com/rayon-rs/rayon), [zip](https://github.com/zip-rs/zip2), [rfd](https://github.com/PolyMeilex/rfd) e [egui-phosphor](https://github.com/amPerl/egui-phosphor) (ícones).

## Próximos passos

- [ ] Remoção de fundo com IA (ONNX Runtime via [`ort`](https://github.com/pykeio/ort) + [BiRefNet](https://github.com/ZhengPeng7/BiRefNet) / U²-Net, com o modelo baixado sob demanda)
- [ ] Exportar DDS com compressão BC1–BC7 ([`image_dds`](https://github.com/ScanMountGoat/image_dds))
- [ ] Modos de mesclagem (multiplicar, sobrepor, …) e composição na GPU
- [ ] Varinha mágica
- [ ] Seamless por síntese de textura (sem a "mancha" do cross-fade)
- [ ] Visualizar um canal isolado no canvas
- [ ] Interface em inglês (i18n)
- [ ] Instaladores para Windows, Linux e macOS

Contribuições são bem-vindas: abra uma issue ou um pull request.

## Licença

Licenciado sob a sua escolha de [MIT](LICENSE-MIT) ou [Apache 2.0](LICENSE-APACHE).

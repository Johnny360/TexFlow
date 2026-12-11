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
| 🧱 | **Camadas** | Visibilidade, opacidade, travar, reordenar, duplicar, mesclar, renomear (duplo clique) |
| 🎭 | **Máscaras de camada** | Escondem partes da camada sem apagar pixels; pinte com branco ou preto |
| 🧲 | **Modo snap** | Ao mover, as imagens grudam nas bordas umas das outras e da tela |
| 🚧 | **Sem sobreposição** | As imagens não atravessam umas às outras ao arrastar |
| 🔲 | **Organizar como atlas** | Distribui todas as camadas sem sobreposição (MaxRects), com espaçamento e tamanho em potência de 2. Funciona com o snap ligado ou desligado |
| ♾️ | **Criador de seamless** | Torna a camada (ou só a área selecionada) repetível na horizontal, na vertical ou nos dois sentidos, com prévia repetida. Bom para trim sheets: selecione uma faixa de cada vez |
| 🔁 | **Prévia repetida** | Mostra o documento em 3×3 no canvas para conferir as emendas (`T`) |
| 🪟 | **Layout ajustável** | O painel de camadas pode ficar à direita, à esquerda ou como janela flutuante |
| 🏁 | **Fundo da transparência** | Quadriculado escuro, quadriculado claro, preto ou branco; zoom pixelado ou suave |
| 🎚️ | **Ajustes de imagem** | Brilho, contraste, exposição, matiz, saturação, gama, níveis e inverter, com prévia ao vivo. Na camada ativa, em todas as camadas ou só dentro da seleção |
| 🪄 | **Remover fundo por cor** | Ícone branco em fundo preto vira branco com transparência, mantendo as bordas suaves. Tem regulagem, **Suavizar bordas** + **Rigidez** (borda lisa e firme, sem serrilhado) e um modo **não destrutivo** que gera uma máscara |
| 🧪 | **Canais** | Extrai R, G, B, A ou luminância para uma camada (ex.: usar só o alpha). **Empacota** mapas em tons de cinza nos canais RGBA (ex.: ORM) |
| 🖌️ | **Pintura** | Pincel e borracha com tamanho, dureza e fluxo; balde de tinta com tolerância; conta-gotas |
| 🎨 | **Preencher com cor sólida** | Na camada ou só na seleção |
| 📋 | **Copiar e colar** | `Ctrl+C`, `Ctrl+X`, `Ctrl+V`, inclusive imagens copiadas de outros programas |
| 💾 | **Projetos `.texf`** | Guardam camadas, posições, opacidade e máscaras |
| 📂 | **Abre** | PNG, JPG, TGA, BMP, TIFF, WebP, DDS, GIF, ICO, HDR, EXR, QOI e **PSD** (com camadas) |
| 📤 | **Exporta** | PNG, JPG (com qualidade), TGA, BMP, TIFF, WebP; o documento inteiro ou só a camada ativa |
| ↩️ | **Desfazer / refazer** | `Ctrl+Z` / `Ctrl+Y` |

Para importar imagens como camadas, basta arrastá-las para a janela. Depois, **Organizar atlas** distribui tudo.

## Atalhos

| Tecla | Ação | Tecla | Ação |
|---|---|---|---|
| `V` | Mover | `Ctrl+N` | Novo documento |
| `M` | Seleção retangular | `Ctrl+O` | Abrir |
| `B` | Pincel | `Ctrl+Shift+I` | Importar como camadas |
| `E` | Borracha | `Ctrl+S` / `Ctrl+Shift+S` | Salvar / Salvar como |
| `G` | Balde de tinta | `Ctrl+E` / `Ctrl+Shift+E` | Exportar imagem / camada |
| `I` | Conta-gotas | `Ctrl+A` / `Ctrl+D` / `Ctrl+I` | Selecionar tudo / desmarcar / inverter |
| `H` ou `Espaço` | Navegar | `Ctrl+J` | Duplicar camada |
| `[` / `]` | Tamanho do pincel | `Ctrl+0` / `Ctrl+1` | Enquadrar / 100% |
| `X` | Trocar cores | `Del` | Apagar conteúdo |
| `T` | Prévia repetida | `Shift` ao mover | Travar eixo |

Roda do mouse dá zoom e o botão do meio arrasta a tela.

## Formato `.texf`

Um `.texf` é um ZIP comum, fácil de inspecionar e de ler em outras ferramentas:

```
manifest.json      tamanho do documento e lista de camadas (nome, posição, opacidade, …)
layers/<n>.png     pixels de cada camada
masks/<n>.png      máscaras, quando existirem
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
  ops/           operações de imagem sem UI (testáveis): adjust, alpha, atlas, channels, paint, seamless
```

Bibliotecas principais: [egui/eframe](https://github.com/emilk/egui) (interface), [image](https://github.com/image-rs/image) (formatos), [psd](https://github.com/chinedufn/psd), [rayon](https://github.com/rayon-rs/rayon), [zip](https://github.com/zip-rs/zip2), [rfd](https://github.com/PolyMeilex/rfd) e [egui-phosphor](https://github.com/amPerl/egui-phosphor) (ícones).

## Próximos passos

- [ ] Remoção de fundo com IA (ONNX Runtime via [`ort`](https://github.com/pykeio/ort) + [BiRefNet](https://github.com/ZhengPeng7/BiRefNet) / U²-Net, com o modelo baixado sob demanda)
- [ ] Exportar DDS com compressão BC1–BC7 ([`image_dds`](https://github.com/ScanMountGoat/image_dds))
- [ ] Modos de mesclagem (multiplicar, sobrepor, …) e composição na GPU
- [ ] Seleção por laço e varinha mágica
- [ ] Redimensionar e rotacionar camadas
- [ ] Seamless por síntese de textura (sem a "mancha" do cross-fade)
- [ ] Visualizar um canal isolado no canvas
- [ ] Interface em inglês (i18n)
- [ ] Instaladores para Windows, Linux e macOS

Contribuições são bem-vindas: abra uma issue ou um pull request.

## Licença

Licenciado sob a sua escolha de [MIT](LICENSE-MIT) ou [Apache 2.0](LICENSE-APACHE).

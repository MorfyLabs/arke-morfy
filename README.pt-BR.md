<p align="center"><img src="crates/app/assets/brand/arke.svg" width="96" alt="Arke logo"></p>

<h1 align="center">Arke Morfy</h1>

<p align="center"><a href="README.md">English</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a> · <a href="README.ja.md">日本語</a> · <a href="README.de.md">Deutsch</a> · <a href="README.es.md">Español</a> · <b>Português (Brasil)</b> · <a href="README.ru.md">Русский</a> · <a href="README.fr.md">Français</a> · <a href="README.ko.md">한국어</a></p>

<p align="center">O <a href="https://github.com/Koimsurai/Arke">Arke</a> com o visual do Explorador de Arquivos do Windows e uma barra de tarefas própria, opcional. Escrito em Rust, um único exe.</p>

> [!NOTE]
> Esta é uma **versão modificada** do [Arke](https://github.com/Koimsurai/Arke), de Koimsurai,
> alterada em dezembro de 2026 e mantida pela MorfyLabs. Não é o projeto original nem é suportada
> pelo autor dele. Licença: a mesma, [AGPL-3.0](LICENSE).

**🇺🇸 [Read in English](README.md)**

## Baixar

[**arke.exe** (Windows x64, sem instalador)](https://github.com/MorfyLabs/arke-morfy/releases/latest)

Baixe só [deste repositório](https://github.com/MorfyLabs/arke-morfy/releases); o projeto não tem
site. O app se atualiza sozinho a partir das versões publicadas aqui e só instala arquivos assinados
com a chave de atualização deste projeto.

> [!IMPORTANT]
> A versão publicada mais recente, **0.15.1**, tem o visual do Explorador. A **Barra Morfy** e a
> integração da cópia portátil descritas abaixo estão no código-fonte e ainda não saíram em nenhuma
> versão: para usá-las, [compile a partir do código](#compilar).

## Arke e Arke Morfy

| | Arke | Arke Morfy |
|---|---|---|
| Janela | Layout próprio | Organizada como o Explorador (o layout do Arke continua com as guias na lateral) |
| Cores e ícones | Temas do Arke | Os do Windows |
| Barra de tarefas | Não tem | Barra Morfy, opcional |
| Cópia portátil | Nunca altera o Windows | Pode ocupar o lugar do Explorador, se você pedir |
| Atualizações | Versões do Arke | Este repositório, com chave própria |

Todo o resto é o Arke: guias e painéis, busca, pré-visualização, arquivos compactados e o mais. Veja
[docs/features.md](docs/features.md) (em inglês).

## O visual do Explorador

- Guias na barra de título, linha do endereço, barra de comandos (Novo, recortar, copiar, colar,
  renomear, compartilhar, excluir, Classificar, Visualizar, Detalhes) e barra de status.
- Painel lateral do Explorador, sem itens repetidos: Início, Galeria, OneDrive, pastas fixadas, Este
  Computador e Rede.
- Cores, tamanhos, ícones do Windows e nomes de pastas como o Windows mostra.
- Números no formato brasileiro quando o app está em português.

## A Barra Morfy

Uma barra de tarefas escrita em Rust que ocupa o lugar da barra do Windows. **Vem desativada.** Ligue
em **Ver mais > Barra Morfy** ou em **Configurações > Geral**; ela também pode abrir junto com o
Windows. A barra do Windows fica apenas escondida e volta quando a Morfy é fechada.

- **Iniciar:** itens fixados e recentes, Desligar e uma busca própria de programas e dos arquivos das
  suas pastas, sem resultados da internet.
- **Programas:** os ícones fixados na barra do Windows, fixar e desafixar, arrastar para reordenar,
  miniaturas ao passar o mouse, menu do botão direito para trocar ou fechar janelas, contador de
  notificações, e segurar um arquivo sobre um ícone traz a janela dele.
- **Downloads:** os downloads mais recentes a um clique.
- **Ajustes rápidos:** Wi-Fi, Bluetooth, modo avião, luz noturna, economia de energia, ponto de
  acesso móvel, compartilhamento por proximidade, transmitir, projetar, acessibilidade, legendas ao
  vivo, brilho, volume, saída de som e bateria.
- **Notificações e calendário.**
- **Perto do relógio:** os ícones que os programas colocam ali, o volume pela rodinha do mouse sobre
  a barra e "mostrar a área de trabalho" no canto direito.

A busca, a pilha de Downloads e o volume pela rodinha são as partes mais novas: compilam e passam nos
testes, mas ainda não foram experimentadas na tela.

**Quanto custa:** o `explorer.exe` continua rodando por baixo, então a barra é um acréscimo. Em um PC
de 12 núcleos, parada, ela usou cerca de 47 MB de memória e menos de 1% de um núcleo.

## No lugar do Explorador de Arquivos

Em **Configurações > Integração**, ligue **Abrir pastas no Arke** (as pastas abertas por outros
programas e o "Mostrar na pasta" vão para o Arke) e, se quiser, também o **Win+E**. O Arke precisa
estar rodando para isso, então ligue também o início junto com o Windows.

Uma cópia em [modo portátil](docs/system-changes.md) (com uma pasta `data` ou um arquivo `portable`
ao lado do `arke.exe`) não altera nada no Windows. Para deixá-la abrir as pastas, crie um arquivo
vazio chamado `integrar` na mesma pasta, reabra o Arke e ligue as opções.

O que continua usando o Explorador: as janelas "Abrir" e "Salvar" dos outros programas, programas
executados como administrador, lugares que o Arke não mostra (Painel de Controle, Rede, celular) e o
processo `explorer.exe`, que desenha a área de trabalho. Os arquivos continuam abrindo no programa
padrão de cada tipo.

## Compilar

Precisa do Rust (a versão está em [rust-toolchain.toml](rust-toolchain.toml)) e das Build Tools do
Visual Studio.

```powershell
$env:ARKE_RELEASES_REPO = "MorfyLabs/arke-morfy"
cargo build --release --bin arke
```

Testes: `cargo nextest run --workspace`.

## Créditos e licença

A maior parte do programa é o [Arke](https://github.com/Koimsurai/Arke), Copyright © 2026 Koimsurai
([NOTICE](NOTICE)). Distribuído sob a [AGPL-3.0](LICENSE). Os avisos de terceiros estão em
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) e
[THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).

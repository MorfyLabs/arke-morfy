<p align="center"><img src="crates/app/assets/brand/arke.svg" width="96" alt="Arke logo"></p>

<h1 align="center">Arke Morfy</h1>

<p align="center"><a href="README.md">English</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a> · <a href="README.ja.md">日本語</a> · <a href="README.de.md">Deutsch</a> · <a href="README.es.md">Español</a> · <b>Português (Brasil)</b> · <a href="README.ru.md">Русский</a> · <a href="README.fr.md">Français</a> · <a href="README.ko.md">한국어</a></p>

<p align="center">O <a href="https://github.com/Koimsurai/Arke">Arke</a> com o visual do Explorador de Arquivos do Windows. Rápido, escrito em Rust, um único exe.</p>

> [!NOTE]
> Esta é uma **versão modificada** do [Arke](https://github.com/Koimsurai/Arke), de Koimsurai,
> alterada em dezembro de 2026 e mantida pela MorfyLabs. Não é o projeto original nem é suportada
> pelo autor dele. Licença: a mesma, [AGPL-3.0](LICENSE).

## Baixar

[**arke.exe** (Windows x64, portátil)](https://github.com/MorfyLabs/arke-morfy/releases/latest)

Baixe só [deste repositório](https://github.com/MorfyLabs/arke-morfy/releases); o projeto não tem site. O app se atualiza sozinho a
partir das versões publicadas aqui e só instala arquivos assinados com a chave de atualização deste
projeto.

## O que mudou em relação ao Arke

- Janela organizada como a do Explorador: guias na barra de título, linha do endereço, barra de
  comandos (Novo, recortar, copiar, colar, renomear, compartilhar, excluir, Classificar, Visualizar,
  Detalhes) e barra de status.
- Painel lateral do Explorador, sem itens repetidos: Início, Galeria, OneDrive, pastas fixadas, Este
  Computador e Rede.
- Cores, tamanhos, ícones do Windows e nomes de pastas como o Windows mostra.
- Números no formato brasileiro quando o app está em português.
- Atualizações vindas deste repositório.

Com as guias na lateral, o layout original do Arke continua valendo.

## Compilar

Precisa do Rust (a versão está em [rust-toolchain.toml](rust-toolchain.toml)) e das Build Tools do
Visual Studio.

```powershell
$env:ARKE_RELEASES_REPO = "MorfyLabs/arke-morfy"
cargo build --release --bin arke
```

Testes: `cargo nextest run --workspace`.

## Créditos e licença

Quase todo o programa é o [Arke](https://github.com/Koimsurai/Arke), Copyright © 2026 Koimsurai
([NOTICE](NOTICE)). Distribuído sob a [AGPL-3.0](LICENSE).
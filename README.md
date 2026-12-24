<div align="center">
  <img src="./.github/assets/arke-morfy-overview-v1.webp" alt="Arke Morfy para Windows com abas na lateral e prévia de imagem no painel direito" width="100%" />

  <p><strong>Organize arquivos em abas, compare pastas lado a lado e veja prévias sem abrir outro programa.<br />Para Windows x64, sem instalador.</strong></p>

  <p>
    <a href="https://github.com/MorfyLabs/arke-morfy/releases/latest"><img src="https://img.shields.io/github/v/release/MorfyLabs/arke-morfy?style=for-the-badge&logo=github&color=F26305" alt="Última versão" /></a>
    <img src="https://img.shields.io/badge/Rust-000000?style=for-the-badge&logo=rust&logoColor=white" alt="Rust" />
    <img src="https://img.shields.io/badge/Windows-x64-0078D4?style=for-the-badge" alt="Windows x64" />
    <a href="LICENSE"><img src="https://img.shields.io/badge/Licen%C3%A7a-AGPL--3.0-FFC233?style=for-the-badge" alt="Licença AGPL-3.0" /></a>
  </p>

  <p>
    <a href="https://github.com/MorfyLabs/arke-morfy/releases/latest/download/arke.exe"><img src="./.github/assets/baixar-windows.svg" alt="Baixar para Windows" width="240" /></a>
    &nbsp;
    <a href="https://github.com/MorfyLabs/arke-morfy/releases"><img src="./.github/assets/todas-as-versoes.svg" alt="Ver todas as versões" width="240" /></a>
  </p>
  <p align="center"><a href="README.en.md">English</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-TW.md">繁體中文</a> · <a href="README.ja.md">日本語</a> · <a href="README.de.md">Deutsch</a> · <a href="README.es.md">Español</a> · <b>Português (Brasil)</b> · <a href="README.ru.md">Русский</a> · <a href="README.fr.md">Français</a> · <a href="README.ko.md">한국어</a></p>
</div>

---

## O que faz

- **Abas e painéis** permitem abrir várias pastas na mesma janela e arrastar arquivos de uma para outra.
- **Busca e prévias** ajudam a encontrar um arquivo e conferir o conteúdo antes de abrir.
- **Visual do Explorador de Arquivos** com abas no topo, barra de endereço, comandos e os ícones do Windows. Se preferir o visual original do Arke mostrado na capa, use as abas na lateral.
- **Atalhos na lateral** para Início, Galeria, OneDrive, pastas fixadas, Este Computador e Rede.
- **Português do Brasil** com vírgula como separador decimal.

## Como usar

1. [Baixe o arke.exe](https://github.com/MorfyLabs/arke-morfy/releases/latest/download/arke.exe) e salve na pasta onde quer manter o programa.
2. Abra o arquivo. O próprio app procura atualizações nas [versões da MorfyLabs](https://github.com/MorfyLabs/arke-morfy/releases) e só instala arquivos assinados com a chave do projeto.
3. Para abrir pastas pelo Arke, ative **Configurações > Integração > Abrir pastas no Arke**. Você também pode ativar **Win+E**. Deixe o Arke rodando ou configure a inicialização com o Windows.

As janelas de abrir e salvar de outros programas continuam iguais. O Explorador ainda cuida da área de trabalho e de locais como o Painel de Controle. A integração não se aplica a programas executados como administrador.

## Recursos em desenvolvimento

> [!IMPORTANT]
> A versão **0.15.1** já traz o visual do Explorador. Para testar a Barra Morfy ou a integração no modo portátil, [compile o código atual](#como-compilar).

**Barra Morfy**

A barra vem desativada. Ligue em **Ver mais > Barra Morfy** ou em **Configurações > Geral**. A barra do Windows fica oculta e volta quando você fecha a Barra Morfy.

- **Iniciar** reúne itens fixados, arquivos recentes e busca local de programas e arquivos.
- **Programas** podem ser fixados e reordenados. Passe o mouse sobre um ícone para ver as janelas abertas.
- **Downloads** mostra os arquivos mais recentes.
- **Ajustes rápidos** dão acesso a Wi-Fi, Bluetooth, brilho e som. Ao lado do relógio ficam as notificações e o calendário.

A busca, a lista de downloads e o ajuste de volume pela roda do mouse ainda precisam de testes na interface.

**Modo portátil**

Uma pasta `data` ou um arquivo `portable` ao lado do `arke.exe` ativa o [modo portátil](docs/system-changes.md). Por padrão, ele não altera o Windows. Para permitir a integração, crie um arquivo vazio chamado `integrar`, sem extensão, na mesma pasta. Reinicie o Arke e ative as opções em **Configurações > Integração**.

## Como compilar

Instale o [Rust na versão indicada pelo projeto](rust-toolchain.toml) e o Visual Studio Build Tools. Na raiz do repositório, execute no PowerShell

```powershell
$env:ARKE_RELEASES_REPO = "MorfyLabs/arke-morfy"
cargo build --release --bin arke
```

Para rodar os testes, use `cargo nextest run --workspace`.

## Documentação

[Recursos do Arke](docs/features.md) · [Integração com o Windows](docs/system-changes.md) · [Guia de contribuição](CONTRIBUTING.md)

## Créditos e licença

O Arke Morfy é uma versão do [Arke](https://github.com/Koimsurai/Arke) modificada em dezembro de 2026 e mantida pela MorfyLabs. Koimsurai, autor do projeto original, não oferece suporte a esta versão.

Copyright © 2026 Koimsurai. Distribuído sob a [AGPL-3.0](LICENSE). Consulte os [créditos](NOTICE), os [avisos](THIRD_PARTY_NOTICES.md) e as [licenças de terceiros](THIRD_PARTY_LICENSES.md).

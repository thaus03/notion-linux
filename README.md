# Notion Linux

Cliente desktop não oficial e leve para o Notion no Linux, construído com **Tauri v2** (Rust + WebKitGTK) e empacotado nativamente em **`.deb`** e **`.rpm`**.

> **Aviso:** Este é um projeto independente e não possui vínculo oficial com a Notion Labs, Inc.

## Recursos (v0.2)

- **Notion Web em janela desktop dedicada** (`app.notion.com`) com persistência de sessão e cookies em `~/.local/share/dev.thaus03.notion-linux`.
- **Barra de abas integrada:** crie, alterne e feche múltiplas abas na janela principal (`Ctrl+T`, `Ctrl+W`, `Ctrl+PageDown`, `Ctrl+PageUp` ou pelos botões da barra) com títulos sincronizados.
- **Atalho global do sistema:** pressione `Ctrl+Alt+N` (configurável) para mostrar, focar ou ocultar a janela principal de qualquer aplicativo (no Wayland, o compositor pode restringir atalhos globais).
- **Preferências persistentes (`Ctrl+,`):** interface dedicada para configurar minimizar para a bandeja, zoom padrão (50%–250%) e atalho global, salvos em `~/.config/dev.thaus03.notion-linux/preferences.json`.
- **Login OAuth (Google, Apple, Microsoft, SSO):** popups de autenticação abrem em janela secundária focada compartilhando a mesma sessão.
- **Links externos no navegador padrão:** navegações e `target="_blank"` fora do Notion/OAuth abrem automaticamente no navegador do sistema.
- **Bandeja do sistema (tray):** fechar a janela principal minimiza para a bandeja (configurável em Preferências ou via `--no-tray-minimize`).
- **Múltiplas janelas:** abra janelas adicionais (`Ctrl+N` ou pela bandeja) compartilhando a sessão.
- **Protocolo `notion://`:** instância única que intercepta links `notion://...` e navega diretamente para a página correspondente.
- **Atalhos de teclado:**
  - `Ctrl+T` — Nova aba
  - `Ctrl+PageDown` / `Ctrl+PageUp` — Próxima aba / Aba anterior
  - `Ctrl+N` — Nova janela
  - `Ctrl+W` — Fechar aba / janela
  - `Ctrl+,` — Preferências
  - `Ctrl+Q` — Sair
  - `Ctrl+Alt+N` — Atalho global (mostrar / ocultar)
  - `Alt+Left` / `Alt+Right` — Voltar / Avançar
  - `Ctrl+R` — Recarregar
  - `Alt+Home` — Ir para a página inicial
  - `Ctrl+=` / `Ctrl+-` / `Ctrl+0` — Zoom (+ / - / padrão)
  - `F11` — Tela cheia
- **Compatibilidade de GPU (Wayland + NVIDIA, VPS/VM sem GPU e xrdp):** detecta automaticamente Wayland com NVIDIA, ausência de nó de renderização DRM (`/dev/dri/renderD*`) ou sessão `xrdp`, definindo `WEBKIT_DISABLE_DMABUF_RENDERER=1` para evitar tela branca e reduzir CPU/RAM em renderização por software.
  - Forçar modo de compatibilidade: `notion-linux --gpu-compat` (ou `NOTION_LINUX_DISABLE_DMABUF=1`)
  - Desativar detecção automática: `NOTION_LINUX_KEEP_DMABUF=1`
- **Recuperação de dados locais (manter login):** o app desativa automaticamente o cache experimental `OPFS:PageCache` (`shared-worker`) do Notion no WebKitGTK para evitar travamentos em reaberturas e múltiplas abas (`NOTION_LINUX_ALLOW_OPFS_CACHE=1` para reativar). Se ainda houver travamento no carregamento, use **Arquivo → Limpar dados locais (manter login)** ou inicie com `notion-linux --reset-local-storage` (faz backup automático de `localstorage/` preservando `cookies`).

## Instalação

Baixe o pacote `.deb` (Ubuntu/Debian) ou `.rpm` (Fedora/RHEL/openSUSE) na página de [Releases](https://github.com/thaus03/notion-linux/releases):

```bash
# Ubuntu / Debian
sudo apt install ./notion-linux_*.deb

# Fedora / RHEL
sudo dnf install ./notion-linux-*.rpm
```

## Desenvolvimento e build local

### Pré-requisitos (Ubuntu / Debian)

```bash
sudo apt-get update
sudo apt-get install -y \
  libwebkit2gtk-4.1-dev \
  libgtk-3-dev \
  libayatana-appindicator3-dev \
  librsvg2-dev \
  libssl-dev \
  patchelf \
  rpm \
  pkg-config
```

### Executar e testar

```bash
cd src-tauri
cargo test
cargo clippy --all-targets -- -D warnings
cargo run
```

### Gerar pacotes `.deb` e `.rpm`

```bash
cargo install tauri-cli --version "^2" --locked
cargo tauri build --bundles deb,rpm
```

Os pacotes são gerados em `src-tauri/target/release/bundle/deb/` e `src-tauri/target/release/bundle/rpm/`.

## Limitações conhecidas

- **Recursos proprietários do app oficial Windows/macOS:** o cache offline proprietário em SQLite e a captura de áudio do *AI Meeting Notes* não existem em clientes web externos.
- **Uso de memória e abas inativas:** o pacote instalado é ~3 MiB (vs. >100 MiB no Electron), a barra de abas usa GTK3 nativo (sem processo WebKit extra) e o WebKitGTK roda com `CacheModel::DocumentBrowser`, `MemoryPressureSettings` no `WebKitNetworkProcess` (padrão `256` MiB via `NOTION_LINUX_WEBKIT_MEMORY_LIMIT_MB`, `0` para desativar), page-cache desativado e WebGL desativado apenas no modo sem GPU. Abas inativas são descarregadas automaticamente após 30 s (configurável em **Preferências** ou sob demanda em **Navegação → Descarregar abas inativas agora**), recarregando a URL salva ao voltar sem perder o login. O custo base da aba ativa continua limitado pelo próprio Notion Web (SPA JavaScript/DOM + `WebKitNetworkProcess`).
- **Ambientes sem GPU (VPS / VM / xrdp):** o app desativa automaticamente o renderizador DMABUF do WebKitGTK quando não há `/dev/dri/renderD*` ou sob `xrdp`, evitando renderização OpenGL por software (`llvmpipe`) que eleva o uso de CPU em repouso.

## Licença

[MIT](LICENSE)

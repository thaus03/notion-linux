# Notion Linux

Cliente desktop não oficial para o [Notion](https://www.notion.so) no Linux, construído com **Electron (Chromium/Blink)** e distribuído em pacotes nativos **`.deb`** e **`.rpm`**.

> Projeto independente, não afiliado à Notion Labs, Inc.

## Recursos

- **Motor Chromium/Blink (Electron):** renderização, `IndexedDB`, `OPFS`, `Service Worker` e sincronização do Notion Web idênticos ao Chrome/cliente oficial Windows.
- **Sessão persistente:** login, cookies e preferências preservados entre execuções.
- **Barra de abas integrada:** múltiplas páginas na janela principal (`Ctrl+T`, `Ctrl+W`, `Ctrl+Tab`, `Ctrl+Shift+Tab`, `Ctrl+1..9`), exibida automaticamente a partir de 2 abas.
- **Descarregamento automático de abas inativas:** libera o processo de renderização de abas em segundo plano após 30 s (configurável em Preferências: 15 s a 5 min, ou desativado) e recarrega URL, zoom e histórico de navegação (`Alt+←`/`Alt+→`) ao voltar sem perder login.
- **Múltiplas janelas e popups OAuth:** `Ctrl+N` abre nova janela; fluxos de login (Google, Apple, Microsoft, SSO/Okta/Auth0) abrem dentro do app; links externos abrem no navegador padrão do sistema.
- **Bandeja do sistema (Tray):** minimizar para a bandeja ao fechar, alternar visibilidade, abrir abas/janelas e acessar Preferências.
- **Atalho global:** mostrar/ocultar a janela principal de qualquer lugar (`Ctrl+Alt+N` por padrão, configurável em Preferências).
- **Preferências persistentes (`Ctrl+,`):** salvas em `~/.config/dev.thaus03.notion-linux/preferences.json`.
- **Protocolo `notion://` e instância única:** links `notion://` abrem diretamente no cliente já em execução.
- **Fallback automático de GPU:** detecta ambientes sem render node em `/dev/dri`, sessões `xrdp` ou Wayland + NVIDIA e ativa renderização por software automaticamente (também controlável via `--gpu-compat`, `NOTION_LINUX_GPU_COMPAT=1` ou `NOTION_LINUX_KEEP_GPU=1`).

## Atalhos

| Atalho | Ação |
| :--- | :--- |
| `Ctrl+Alt+N` | Mostrar / ocultar janela (global, configurável) |
| `Ctrl+T` | Nova aba |
| `Ctrl+W` | Fechar aba (ou janela) |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Próxima aba / aba anterior |
| `Ctrl+PageDown` / `Ctrl+PageUp` | Próxima aba / aba anterior |
| `Ctrl+1` … `Ctrl+9` | Ir para aba específica |
| `Ctrl+N` | Nova janela |
| `Ctrl+,` | Abrir Preferências |
| `Ctrl+R` / `F5` | Recarregar |
| `Ctrl+Shift+R` | Forçar recarregamento ignorando cache |
| `Alt+←` / `Alt+→` | Voltar / Avançar |
| `Alt+Home` | Ir para a página inicial do Notion |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Aumentar / Diminuir / Zoom padrão |
| `F11` | Alternar tela cheia |
| `Ctrl+Q` | Sair completamente |

## Consumo de recursos

Em testes em Linux sem GPU (Ubuntu 24.04):

- **1–2 abas ociosas** (com descarregamento padrão de 30 s): ~3–9% de CPU e ~710–930 MiB PSS (equivalente ao Google Chrome rodando o Notion Web).
- **Múltiplas abas carregadas simultaneamente** (descarregamento desativado): a memória cresce proporcionalmente ao número de abas (ex.: ~1,5–1,65 GiB PSS com 4 abas carregadas), motivo pelo qual o descarregamento automático de abas inativas vem habilitado por padrão.

## Instalação

### Debian / Ubuntu (`.deb`)

```bash
sudo apt install ./notion-linux_0.3.0_amd64.deb
```

### Fedora / RHEL / openSUSE (`.rpm`)

```bash
sudo dnf install ./notion-linux-0.3.0-1.x86_64.rpm
```

## Desenvolvimento e Build

Pré-requisitos: Node.js 20+ (recomendado 22), `npm`, `fakeroot` e `rpm` (para empacotamento `.rpm`).

```bash
npm ci
npm run check
npm test
npm start
```

Para gerar os pacotes `.deb` e `.rpm` localmente em `dist-packages/`:

```bash
npm run build:linux
```

## Licença

MIT — veja [LICENSE](LICENSE).

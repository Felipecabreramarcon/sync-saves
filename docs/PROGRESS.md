# 🚀 Status Real do Projeto (Sync Saves)

**Data da Auditoria:** 07/01/2026

---

## 🚦 Visão Geral

O projeto atingiu o status de **MVP Funcional**, mas com pontos de atenção na robustez arquitetural. As funcionalidades principais (Login, Adicionar Jogo, Monitoramento, Backup e Restore) estão operacionais e integradas à nuvem, mas devem ser revisados e reestruturados para evitar bugs e erros de continuedade no codigo, como alucinacoes de agentes e erros de sintaxe, as funcionalidades devem ser refinadas e funcionar de forma correta, com tratativas e validacoes que fazem sentido.

| Módulo | Status | Observação |
|:-------|:-------|:-----------|
| **Frontend** | ✅ Estável | UI moderna (HeroUI v3), Estado reativo (Zustand). |
| **Backend (Rust)** | ✅ Estável | Operações de arquivo, Watcher e SQLite funcionais. |
| **Nuvem (Supabase)** | ✅ Estável | Auth, DB e Storage integrados e seguros (RLS). |
| **Arquitetura Sync** | Em estabilização | O frontend usa a sessão para disparar operações. O Rust comprime, calcula o hash e envia os backups. |
| **Offline First** | Parcial | O SQLite mantém os backups automáticos pendentes por conta e jogo. |

---

## ⚠️ Dívida Técnica e Pontos de Atenção

### 1. Robustez da sincronização

O aplicativo enfileira a alteração antes do debounce. Se for fechado depois disso, o backup fica pendente até a próxima sessão da mesma conta. O aplicativo precisa estar aberto e autenticado para detectar e enfileirar alterações.

### 2. Parâmetros "Hardcoded" (Magic Numbers)
Existem intervalos fixos no código que podem afetar a experiência do usuário:
*   A lista de caminhos monitorados é atualizada a cada dois segundos. Os eventos já monitorados são processados continuamente.
*   **Sync Debounce (5s)**: O sistema espera 5 segundos de inatividade no arquivo antes de iniciar o upload.
*   As alterações recebidas durante os 30 segundos de cooldown ficam agendadas para o fim do intervalo.

### 3. Fila de backups

O aplicativo consulta a `sync_queue` no início da sessão e a cada minuto. Uma falha mantém o backup pendente. Um upload confirmado ou um resultado de conteúdo inalterado conclui o item.

### 4. Deep Link em Desenvolvimento
*   O redirecionamento pós-login (`sync-saves://`) funciona em produção, mas falha no ambiente de desenvolvimento Windows (`npm run tauri:dev`) devido à ausência de registro no Windows Registry sem o instalador.

---

## ✅ Funcionalidades Entregues

### Core
- [x] **Autenticação Google**: Login via navegador e captura de sessão.
- [x] **Gestão de Dispositivos**: Registro automático de hardware e identificação única (UUID).
- [x] **File Watcher**: Monitoramento recursivo de pastas de save.
- [x] **Compressão**: ZIP de pastas inteiras antes do envio.

### Interface (UI/UX)
- [x] **Glassmorphism**: Design premium com HeroUI v3.
- [x] **Feedback Visual**: Toasts para sucesso/erro e timeline de atividades (Logs).
- [x] **Settings**: Configuração de auto-sync e notificações por jogo.
- [x] **Estabilização UI**: Correção de layout overflows em Cards, Timeline e Dashboard.
- [x] **Redesign Version History**: Header compacto e fixo, scroll interno e alinhamento cronológico.
- [x] **Compatibilidade HeroUI v3**: Implementação de `selectedKey`/`onSelectionChange` em componentes de seleção.
- [x] **Hotfix Timeline**: Correção de erro de compilação `statusColor` e duplicação de componente.
- [x] **Deleção Completa**: Remoção segura de jogos limpando cache, sync queue e metadados de análise.
- [x] **Recent Activity Refactor**: Implementação de Accordion com HeroUI e animações Framer Motion.
- [x] **Tooltip Refined**: Melhoria na mensagem de erro do tooltip para "Sync failed, click to view logs".
- [x] **Steam Search**: Integração com Steam Store API para busca de jogos com capas oficiais e preços.
- [x] **Auto-Discovery**: Preenchimento automático de metadados e busca de caminhos na PCGamingWiki ao selecionar um jogo na Steam.
- [x] **Add Game UI Overhaul**: Redesign completo do modal de adição com layout responsivo, breadcrumbs visuais e grid de caminhos.

### Dados
- [x] **Integridade**: Validação de arquivos via SHA-256 Hash.
- [x] **Segurança**: Dados isolados por usuário via RLS (PostgreSQL).

---

## 📅 Próximos Passos Recomendados

1. Permitir que o usuário configure os tempos de debounce e cooldown nas configurações globais.
2. Otimizar o carregamento de imagens grandes da Steam com cache local.

# Instruções para agentes de IA

Antes de mudar qualquer coisa, leia [`CONTRIBUTING.md`](CONTRIBUTING.md) (mapa do projeto,
fluxos e checagens) e a seção de [`docs/decisoes.md`](docs/decisoes.md) sobre o que você vai
mexer.

Regras que não mudam:

- Textos para o jogador, comentários, commits e docs em **português do Brasil**, sem jargão
  técnico na interface.
- Toda tela do hub funciona com controle, teclado e mouse (elementos focáveis com `data-f`), sem
  diálogos do sistema no caminho principal: o Arkan quer parecer um console.
- Tudo tem que funcionar em **macOS, Linux e Windows**, e com controles diferentes (Xbox,
  PlayStation, Switch, genéricos). O que depende de sistema fica atrás de `cfg` com um caminho
  para cada um (ou um "não tem" explícito); caminho de arquivo é montado no Rust, nunca com "/"
  na página. O CI roda nos três.
- Teste com uma pasta de dados separada: `ARKAN_DATA=/tmp/arkan-teste`. Nunca abra um build de
  teste com a pasta real do usuário (`~/Library/Application Support/arkan` ou
  `~/.local/share/arkan`): o jogo grava o ponto de "Continuar" por cima.
- Antes de dizer que terminou: `cargo test --workspace`, `cargo clippy --workspace` e
  `cd apps/hub && npm run check && npm run build`. Relate falhas com a saída.
- Nada de jogos comerciais, BIOS, cores compilados, segredos ou dados pessoais no repositório.
- Bug de jogo específico: ajuste em `compat/jogos.toml`, com motivo e link da issue do emulador.
- Decisão nova de produto ou arquitetura: registre em `docs/decisoes.md`.
- Mudanças pequenas e focadas; não reescreva o que não foi pedido.

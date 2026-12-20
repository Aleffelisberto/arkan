# Segurança

## Como avisar

Achou uma falha de segurança? **Não abra issue pública.** Conte em particular pelo
[relato privado do GitHub](https://github.com/Aleffelisberto/arkan/security/advisories/new),
com o que dá para fazer, como reproduzir e em qual versão. A resposta vem assim que possível,
e o crédito é seu quando a correção sair (se você quiser).

## O que interessa

O Arkan roda um servidor local (`arkan-hub`) e abre jogos e emuladores; os pontos sensíveis são:

- **O servidor do hub:** escuta só em `127.0.0.1` e só aceita comandos da própria página (origem
  e token checados). Um site qualquer aberto no navegador conseguir mudar algo, ler arquivos ou
  abrir programas é falha.
- **Arquivos:** ler ou escrever fora das pastas de jogos e da pasta de dados do Arkan, ou um
  arquivo de jogo/zip preparado que faça isso (caminhos com `..`, links simbólicos).
- **Downloads:** cores, capas e jogos livres do Descobrir são baixados de endereços fixos e os
  jogos conferidos por SHA-256. Burlar essa conferência é falha.
- **RetroAchievements:** o token da conta nunca deve sair da máquina, a não ser para o próprio
  RetroAchievements.

Fora do escopo: falhas dentro dos emuladores libretro (avise o projeto de cada um) e jogos que
travam (use o modelo de issue de jogo).

## Versões

Só a última versão publicada recebe correções.

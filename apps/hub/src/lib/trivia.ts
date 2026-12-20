// Curiosidade do dia: um fato da história dos consoles do Arkan, embutido (funciona sem
// internet). No dia de um aniversário, ele vem primeiro; nos outros, um fato que muda todo
// dia, puxando para os consoles que a pessoa tem na biblioteca.
//
// Só datas conferidas, sempre com o país: lançamentos mudam de data de uma região para outra.

export type Con = 'SNES' | 'N64' | 'GBA' | 'PS1' | 'PS2' | 'PSP'

type Dated = { d: number; m: number; y: number; con: Con; t: string }

const DATED: Dated[] = [
  { d: 21, m: 11, y: 1990, con: 'SNES', t: 'o Super Famicom (o SNES do Japão) chegava às lojas japonesas, junto com Super Mario World.' },
  { d: 23, m: 8, y: 1991, con: 'SNES', t: 'o Super Nintendo chegava aos Estados Unidos.' },
  { d: 21, m: 11, y: 1991, con: 'SNES', t: 'saía no Japão The Legend of Zelda: A Link to the Past.' },
  { d: 19, m: 3, y: 1994, con: 'SNES', t: 'saía no Japão Super Metroid.' },
  { d: 11, m: 3, y: 1995, con: 'SNES', t: 'saía no Japão Chrono Trigger, feito pelos criadores de Final Fantasy e Dragon Quest juntos.' },
  { d: 23, m: 6, y: 1996, con: 'N64', t: 'o Nintendo 64 chegava ao Japão, com Super Mario 64 na estreia.' },
  { d: 29, m: 9, y: 1996, con: 'N64', t: 'o Nintendo 64 chegava aos Estados Unidos.' },
  { d: 14, m: 12, y: 1996, con: 'N64', t: 'saía no Japão Mario Kart 64.' },
  { d: 25, m: 8, y: 1997, con: 'N64', t: 'saía nos Estados Unidos GoldenEye 007.' },
  { d: 21, m: 11, y: 1998, con: 'N64', t: 'saía no Japão The Legend of Zelda: Ocarina of Time.' },
  { d: 3, m: 12, y: 1994, con: 'PS1', t: 'o PlayStation chegava às lojas do Japão.' },
  { d: 9, m: 9, y: 1995, con: 'PS1', t: 'o PlayStation chegava aos Estados Unidos.' },
  { d: 31, m: 1, y: 1997, con: 'PS1', t: 'saía no Japão Final Fantasy VII.' },
  { d: 23, m: 12, y: 1997, con: 'PS1', t: 'saía no Japão Gran Turismo.' },
  { d: 3, m: 9, y: 1998, con: 'PS1', t: 'saía no Japão Metal Gear Solid.' },
  { d: 4, m: 3, y: 2000, con: 'PS2', t: 'o PlayStation 2 chegava ao Japão.' },
  { d: 26, m: 10, y: 2000, con: 'PS2', t: 'o PlayStation 2 chegava aos Estados Unidos.' },
  { d: 26, m: 10, y: 2004, con: 'PS2', t: 'saía nos Estados Unidos GTA: San Andreas, no aniversário de 4 anos do PS2 por lá.' },
  { d: 22, m: 3, y: 2005, con: 'PS2', t: 'saía nos Estados Unidos God of War.' },
  { d: 21, m: 3, y: 2001, con: 'GBA', t: 'o Game Boy Advance chegava ao Japão.' },
  { d: 11, m: 6, y: 2001, con: 'GBA', t: 'o Game Boy Advance chegava aos Estados Unidos.' },
  { d: 14, m: 2, y: 2003, con: 'GBA', t: 'o Game Boy Advance SP, o de abrir e fechar com tela iluminada, chegava ao Japão.' },
  { d: 21, m: 11, y: 2002, con: 'GBA', t: 'saíam no Japão Pokémon Ruby e Sapphire.' },
  { d: 29, m: 1, y: 2004, con: 'GBA', t: 'saíam no Japão Pokémon FireRed e LeafGreen.' },
  { d: 12, m: 12, y: 2004, con: 'PSP', t: 'o PSP, o primeiro portátil da Sony, chegava às lojas do Japão.' },
  { d: 24, m: 3, y: 2005, con: 'PSP', t: 'o PSP chegava aos Estados Unidos.' },
]

const FACTS: { con: Con; t: string }[] = [
  { con: 'SNES', t: 'O chip de som do SNES foi feito pela Sony, num projeto de Ken Kutaragi, o mesmo que depois criou o PlayStation.' },
  { con: 'PS1', t: 'O PlayStation nasceu de um leitor de CD que a Sony fazia para o Super Nintendo. A parceria acabou, e a Sony seguiu sozinha.' },
  { con: 'SNES', t: 'As pistas de F-Zero e de Super Mario Kart usam o "Mode 7" do SNES, que gira e inclina uma imagem para parecer chão em 3D.' },
  { con: 'SNES', t: 'Star Fox rodava em 3D no SNES graças a um processador extra dentro do próprio cartucho, o Super FX.' },
  { con: 'N64', t: 'O controle do Nintendo 64 ajudou a popularizar o analógico, e tem três pegadas: dá para segurar de dois jeitos.' },
  { con: 'N64', t: 'O Rumble Pak do N64 encaixava embaixo do controle e funcionava com duas pilhas próprias.' },
  { con: 'N64', t: 'Os cartuchos do N64 carregam quase na hora: muitos jogos não têm tela de carregamento nenhuma.' },
  { con: 'PS1', t: 'A face de baixo dos discos de PlayStation é preta, para diferenciar dos CDs comuns e dificultar cópias.' },
  { con: 'PS1', t: 'Antes de cada jogo, o PlayStation mostra a logo da Sony e um som que virou marca registrada do console.' },
  { con: 'PS2', t: 'O PlayStation 2 é o console mais vendido da história, com mais de 150 milhões de unidades.' },
  { con: 'PS2', t: 'O PS2 roda jogos de PS1 porque tem, lá dentro, o processador do PlayStation original.' },
  { con: 'PS2', t: 'Muita gente comprou o PS2 também como aparelho de DVD: ele chegou quando o DVD ainda era caro.' },
  { con: 'GBA', t: 'O Game Boy Advance tem dentro o processador do Game Boy antigo, por isso roda os cartuchos do Game Boy Color.' },
  { con: 'GBA', t: 'O primeiro Game Boy Advance não tinha luz na tela: jogar no escuro só com lanterna. O SP resolveu isso em 2003.' },
  { con: 'GBA', t: 'A tela do GBA é mais escura e menos saturada que a de um monitor. Por isso o Arkan tem a opção de cores "como no aparelho".' },
  { con: 'SNES', t: 'O SNES europeu e o japonês têm o mesmo formato; o americano é mais quadrado, em cinza e roxo.' },
  { con: 'PSP', t: 'Os jogos de PSP vinham no UMD, um disco de 6 cm dentro de uma capinha de plástico. O mesmo formato também trazia filmes.' },
  { con: 'PSP', t: 'A tela do PSP tem 480 × 272 pixels, já quase em 16:9, numa época em que as TVs ainda eram quadradas.' },
  { con: 'PSP', t: 'A partir do PSP-2000, dava para ligar o portátil na TV com um cabo e jogar na tela grande, como no Arkan.' },
]

export type Trivia = { kicker: string; text: string; con: Con }

/** A curiosidade de `day` (hoje, por padrão). `have`: consoles com jogos na biblioteca. */
export function trivia(have: string[] = [], day = new Date()): Trivia {
  const d = day.getDate()
  const m = day.getMonth() + 1
  const today = DATED.filter((f) => f.d === d && f.m === m)
  // número do dia: muda à meia-noite e é igual o dia inteiro
  const n = Math.floor(new Date(day.getFullYear(), day.getMonth(), day.getDate()).getTime() / 86400000)
  if (today.length) {
    const f = today[n % today.length]
    const years = day.getFullYear() - f.y
    return { kicker: `Hoje, há ${years} anos`, text: cap(f.t), con: f.con }
  }
  const mine = FACTS.filter((f) => have.includes(f.con))
  // dois dias em três, um fato dos consoles da pessoa; no outro, de qualquer um
  const pool = mine.length && n % 3 !== 2 ? mine : FACTS
  const f = pool[n % pool.length]
  return { kicker: 'Curiosidade do dia', text: f.t, con: f.con }
}

const cap = (s: string) => s[0].toUpperCase() + s.slice(1)

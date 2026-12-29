# Memória de continuidade — BUA Dive

## Objetivo

BUA Dive é um agente de uso do computador para Windows x64, escrito em Rust. Combina comandos de voz ou texto, automação por UI Automation e entrada nativa, visão de tela e provedores de modelos. O objetivo imediato é transcrever português brasileiro com precisão e agilidade, inteiramente offline após instalar os arquivos de voz. A execução de tarefas com modelos pode exigir conexão com o provedor escolhido.

## Como retomar o trabalho

Leia este arquivo junto com o código atual e confira o estado do workspace com `git status --short`. Há arquivos novos que podem estar fora do diff padrão. Ao repassar o projeto, inclua esses arquivos. O documento descreve o estado observado nesta máquina. Uma nova IA só terá esse contexto se receber o arquivo ou acessar a pasta.

O programa guarda opções de voz junto com dados de acesso em `%APPDATA%\BUADive-Computer\config.json`. Para diagnosticar a fala, consulte apenas as opções de voz relevantes. Evite compartilhar esse arquivo, o histórico de conversas, gravações ou logs completos com serviços externos.

## Estrutura

| Caminho | Responsabilidade |
| --- | --- |
| `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml` | Workspace, dependências fixadas e versão de Rust |
| `crates/buadive-core/src/config.rs` | Configuração, seleção e migração do pacote de voz |
| `crates/buadive-voice/src/` | Captura, reamostragem, VAD, transcrição e encaminhamento |
| `crates/buadive-voice/src/vosk.rs`, `engine.rs` | Vosk incremental via DLL e seleção do backend |
| `crates/buadive-voice/src/precise.rs`, `mel.rs`, `lexicon.rs` | Segunda passada de alta precisão, características mel do NeMo e vocabulário de comandos e apps |
| `crates/buadive-voice/src/ffi.rs` | Integração legada transcribe.cpp/GGUF |
| `crates/buadive-app/src/install.rs`, `companion.rs`, `main.rs` | Instalação do pacote, interface e comandos de diagnóstico |
| `crates/buadive-uia/`, `buadive-cursor/`, `buadive-agent/`, `buadive-providers/` | Automação UIA, cursor e visão, execução de tarefas e provedores |
| `assets/vosk-pt.conf`, `scripts/voice-pt-compat/` | Ajustes do modelo e adaptador para o executável antigo |
| `README.md`, `scripts/package.ps1` | Uso, compilação e empacotamento |

## Alterações e motivos

- O padrão de voz em português passou do Moonshine inglês para Vosk small pt 0.3, CPU e `libvosk.dll` incremental a 16 kHz. Silero VAD delimita a fala. A captura guarda o começo da fala em memória e pré-calcula os coeficientes de reamostragem para poupar CPU durante a escuta.
- Em `vosk.rs`, o modelo permanece carregado, o programa pede uma prévia a cada 2.048 amostras (128 ms de áudio, sem garantia de que o texto mudou) e o resultado final pode escolher uma alternativa próxima com verbo de abertura e o mesmo aplicativo. Essa regra não deve inventar destinos. Na integração nativa, hipóteses Vosk aparecem na interface e o comando final passa pelas verificações de voz e eco antes do envio. Palavras de parada podem interromper antes disso.
- A frase final em português vem de uma segunda passada com `pt-fastconformer.int8.onnx` (NVIDIA `stt_pt_fastconformer_hybrid_large_pc`, exportado pelo sherpa-onnx, CC BY-NC 4.0, uso não comercial). O Vosk continua responsável pela prévia e pelas palavras de parada. A segunda passada começa com 192 ms de silêncio, em outra thread, e é cancelada se a pessoa voltar a falar. Por isso o limite de silêncio subiu para 640 ms no mínimo sem somar espera. Se o modelo faltar, falhar ou demorar, vale o texto do Vosk.
- `crates/buadive-core/src/portuguese.rs` reescreve comandos completos em português para as formas curtas em inglês que os atalhos de `local.rs` já entendem. Abrir apps e sites, rolar, abas, volume, mídia, cliques e buscas no Google ou YouTube deixam de esperar o modelo. Frase ambígua devolve `None` e vai para o modelo. Botões de envio, compra ou exclusão nunca são clicados por atalho.
- Frases com várias partes: `portuguese::steps` separa as instruções e as exigências ("abra o eBay" / "pesquise por carros antigos no ebay" / "até 5000 dólares" / "não quero Ford"). Durante a fala, `Opening` em `capture.rs` envia `FirstStep` para cada parte já encerrada que abre ou pesquisa algo. O texto ao vivo só vale para nomes de apps e sites. Termos de busca exigem o modelo preciso, no máximo 4 leituras por frase. O harness executa as partes, espera o resto da frase e chama o modelo uma vez com tudo o que falta. Um planejador só, porque há um único mouse e uma única tela.
- Claude Code não permite desligar o raciocínio no Haiku 5.5, só reduzir com `--effort low`. O Haiku 4.5 permite (`MAX_THINKING_TOKENS=0`) e entrou na lista como "no thinking". Não testado com uma assinatura real.
- Comando local de uma etapa dispensa a verificação de resposta do modelo (`needs_model_check` em `harness.rs`). Pedidos com mais etapas continuam presos a ela.
- Na primeira pausa (192 ms), o microfone envia `SpeechPause` com a prévia. `prepare_for_phrase` lê a tela, reabre a sessão do provedor se caiu, ou adianta a verificação do modelo, conforme a frase. `SessionPreparer::snapshot` evita ler a mesma janela duas vezes.
- Uma frase que já é um comando completo termina com 384 ms de silêncio. As demais esperam 640 ms.
- `lexicon.rs` pesa a busca CTC com verbos de comando no começo da frase, nomes de apps instalados, textos visíveis e a frequência de 50 mil palavras. Os pesos foram medidos. Somar o texto do Vosk à busca foi testado e não trouxe ganho.
- A fila do microfone passou de 128 para 2.048 blocos, porque uma fila cheia descarta áudio sem aviso em CPU lenta.
- A configuração seleciona o pacote completo em `%LOCALAPPDATA%\BUADive-Computer\voice-pt-1` quando aplicável. O instalador baixa artefatos fixados, verifica tamanho e SHA-256 e extrai as DLLs e o modelo. A voz inglesa legada permanece disponível em caminhos próprios.
- O agente voltava ao primeiro app porque cada ação focava a janela da última leitura de tela. Quando a própria ação trazia outro app (barra de tarefas, Alt+Tab, navegador lento), essa leitura ficava velha. `executor.rs` agora espera a janela chamada, guarda a troca pendente em `switching` por até 15 s, e `follow_switch` relê a tela antes da próxima ação. Troca feita só pelo usuário não conta, para nunca digitar no app errado. IDs lidos em um app são recusados em outro.
- "E depois…", "aí…", "então…" continuam a tarefa atual em `agenda.rs`. Antes só os conectivos em inglês valiam, e a frase em português pausava a primeira tarefa e depois a retomava.
- `buadive-cursor/src/notch.rs` guarda o lugar da barra (arquivo `bar-position.json` ao lado da configuração). Ela pode ser arrastada e prende no lado mais próximo, dentro da área sem a barra de tarefas. `step_aside` a tira da frente antes de um clique, `move_notch` é a ferramenta da IA, e ela some das capturas de tela enquanto uma tarefa roda.
- Abas: se o navegador não lista as abas por UIA, `find_tab_by_keys` percorre Ctrl+1 a Ctrl+9 lendo o título. "Abre o Discord" procura primeiro a janela, depois a aba, depois o app instalado, e por fim o site. Não testado com um navegador real.
- Medição de 27/12/2026 no PC do usuário (Codex, GPT-6 Sol, 74 chamadas): cada chamada à IA levou cerca de 2 s. A espera pela IA somou 154 dos 185 s de trabalho. Ler a tela do Discord no Brave levou de 0,6 a 0,9 s por ação. Nove chamadas serviram só para pedir uma captura de tela.
- `eye.rs` é o segundo agente, que só observa. `ScreenPrint` (480x270, cerca de 8 ms) percebe a mudança sem IA. Só depois que a tela para ele pergunta ao modelo mais barato da mesma assinatura, em um `ProviderEngine` separado. A descrição entra no pedido principal apenas se a janela continua igual. Animações e a própria barra são ignoradas. Falhas trocam o modelo e aumentam a espera.
- Na primeira sessão real com o observador (68 chamadas), as respostas do modelo principal passaram de cerca de 2 s para 5,6 s em média, e a descrição chegou em só 17 delas. A causa provável, não comprovada, é os dois perguntarem ao mesmo tempo. Agora o observador só consulta o modelo barato fora das tarefas e cancela a consulta quando uma começa. Durante a tarefa, `eye::Pictures` entrega a imagem local pronta, só quando a janela mudou. A ferramenta `screenshot` do modelo principal não roda mais, salvo para guardar ou copiar.
- O registro traz "Model turn: first token X ms, total Y ms" a cada chamada. Usar isso para confirmar ou descartar a causa acima.
- `open_url` abria aba nova em todo endereço que não fosse a página inicial. `load_in_open_tab` agora usa a aba que já mostra o site: Ctrl+L, confirma o foco na barra de endereço, digita, Delete (remove o que o navegador completa) e Enter. Página já aberta não é carregada de novo. Se a barra não puder ser confirmada, abre uma aba como antes. Teclas testadas no Chrome para Linux, não no Brave do usuário.
- Leitura da tela: `without_unnamed_boxes` deixa caixas sem nome fora da consulta UIA, e `recent_tabs` guarda a lista de abas por até 6 s. O ganho no Brave ainda não foi medido.
- Faster Whisper via Python foi descartado neste computador porque o NumPy disponível exigia X86_V2, ausente no Core 2 Quad. Evitar dependência de Python na solução de produção.

## Dois caminhos de integração

O adaptador em `scripts/voice-pt-compat/compat.rs` expõe a ABI transcribe.cpp esperada pelo executável original 2.0.1. A DLL `buadive_pt.dll` usa o mesmo Vosk, mas limita a prévia para evitar que o encaminhamento legado de três palavras execute cedo demais. A instalação antiga foi configurada com essa DLL e `%LOCALAPPDATA%\BUADive-Computer\voice-pt-1\vosk-model-small-pt-0.3\am\final.mdl`, silêncio de 544 ms e correção contextual desativada. O arquivo `previous-voice.json` do pacote de trabalho é o backup das opções anteriores ao adaptador.

A integração nativa carrega `libvosk.dll` diretamente pelo nome da DLL e recebe a pasta do modelo. Não depende do adaptador. O backend legado continua disponível via `ffi.rs`. A build nativa e a instalação completa estão em andamento. Não presumir que o executável nativo já foi instalado ou validado em uso real.

## Memória do que a IA fez, desenhos, fotos e balão (27/12/2026)

- `crates/buadive-agent/src/made.rs`: lista do que a IA criou ou mudou (texto, colagem, desenho, pintura, desfazer), com app, campo, posição na tela, pedido e há quanto tempo. Fica no `ToolExecutor`, vale entre pedidos, some após 3 horas ou ao fechar o app e nunca vai para o disco. Senhas digitadas em campo de senha não entram. A posição vem de `ScreenPrint::changed_area`, comparando a janela antes e 350 ms depois da ação.
- `crates/buadive-agent/src/drawing.rs`: guarda os traços de `draw_strokes`, confere na tela se ainda estão lá e acha as áreas fechadas pela imagem real, não pelos traços enviados, porque um PC ocupado perde pontos do traço. `fill_drawing` escolhe balde e cor no Paint clássico, clica dentro de cada área, confere a cor e desfaz se vazar.
- Durante o streaming, se uma ação precisa esperar a resposta completa, as seguintes também esperam. Sem isso, a troca de aba rodava antes do recorte e o print saía da janela errada.
- Imagem colada não é enviada no mesmo lote: a IA vê a prévia antes do Enter. `snippet {"crop":"photo"}` copia só a foto e dá erro em vez de copiar a janela inteira.
- Frase que termina pedindo outra palavra ("Print da...") espera 1,6 s de silêncio e se junta à continuação. Falta medir com a voz do usuário.
- `crates/buadive-cursor/src/reply.rs`: balão com a resposta escrita, fora das capturas, desligável em Settings > Controls.
- Testado no Wine com Bloco de Notas, WordPad e uma janela que imita o Paint clássico. Não testado no Paint, Discord e Brave reais. Rodar `dive2_loopback` com `--test-threads=1` quando houver tela, pois os testes disputam a mesma janela.

## Histórico de telas e aviso do que mudou (29/12/2026, à tarde)

- Segundo relato de cliques errados ("abra o grupo PF", Discord). No registro: ícones de servidor fora da lista, pontaria ruim na foto sem raciocínio, e um clique que abriu o servidor certo seguido de outro, decidido com a foto da tela antiga, que saiu dele.
- Pedido do usuário: comparar os pixels sem outra IA, guardar 30 telas, avisar a IA do que mudou e ignorar coisas como o relógio, salvo quando o horário importa.
- `changes.rs` descreve a mudança (pixels e nomes dos elementos). `eye::Album` guarda 30 fotos em memória e em `logs/screens` (01.jpg a 30.jpg). A IA recebe a tela de antes e a de agora, um histórico em texto e a ferramenta `recall {"back":N}`.
- `eye::settle` espera a tela parar depois de um passo (até 1,5 s) e relê a lista se ela se mexeu.
- Clique por posição não roda se aquele lugar mudou enquanto a IA pensava (uma vez). Se não mudar nada na tela, a próxima pergunta leva raciocínio.
- Ícones sem nome (servidores do Discord) recebem o nome do texto escondido dentro deles (`engine.rs`). É hipótese: o UIA do Discord não foi inspecionado.
- Não testado no PC.

## Cliques errados (29/12/2026, à tarde)

- Relato do usuário: "sempre que peço para clicar em alguma coisa, ela clica errado". O `latest-trace.md` mostrou "Clique naquele grupo do Pel" no Discord: nenhuma conversa na lista de elementos, clique por coordenada tirada da foto, sem raciocínio, e a tela não mudou.
- A foto chegava (1 imagem, e o DeepSeek V4.1 Flash lê imagem).
- Causa da lista: depois de 50 nós só entravam botões e campos. Os botões do navegador e os nomes dos servidores enchiam isso, e links e itens da página sumiam. Agora links, itens, abas e menus têm 30 vagas a mais (`EXTRA_ROWS` em `buadive-uia/src/engine.rs`).
- Causa da conta: o modelo convertia pixel da foto em posição da tela de cabeça. Agora manda `"at":[horizontal,vertical]` em milésimos da foto, e `pace::aim_at` converte.
- Não testado no PC: falta confirmar que o Discord expõe as conversas como link ou item.

## Segunda IA em fila e "como fazer" (29/12/2026, tarde)

- Pedido do usuário: a segunda IA deve preparar tudo o que falta, entregar cada parte assim que ficar pronta e ensinar a primeira a fazer o que ela não sabe (ele não conseguiu que baixasse o som de um vídeo sem mandar usar o console).
- `ahead.rs`: um pedido para todas as partes que faltam, uma linha JSON por parte, lida conforme chega. `"steps"` roda sozinho; `"how"` vira conselho. Parte além da primeira só roda sozinha se apenas abre algo. Parte que a primeira IA já começou nunca roda depois, só vira conselho.
- Quando o primeiro plano não encerra o pedido, a segunda IA pensa no resto só como conselho (`advice_only`), uma vez por pedido e de novo depois de uma falha. Ninguém espera por conselho.
- A segunda IA explica com o que sabe. Não pesquisa na internet.
- Guia `PLAYER` em `prompt.rs`: som, legenda e velocidade de vídeo são do player, não do Windows.
- Volume não roda no meio da frase quando é a última coisa dita, porque "abaixa o som" pode continuar com "do vídeo".
- Risco conhecido: duas IAs perguntando ao mesmo tempo já atrasaram a principal (veja o observador). Se o programa ficar mais lento, desligar o `think_ahead`.
- Não testado no PC nem com as IAs de verdade.

## Fazer mais durante a fala e lembrar o que fez (29/12/2026)

- Pedido do usuário: só abrir um app acontecia na hora; o resto esperava a frase acabar. Ele também quer que o agente lembre o que está fazendo e o que já fez.
- Comandos que só mudam a vista rodam assim que ditos, sem IA e sem esperar o modelo preciso (`portuguese::is_instant`, `Opening::next_instant`): rolar, ir para a aba N, nova aba, aba seguinte ou anterior, avançar, atualizar, zoom, volume e música. O último comando da frase espera 0,32 s sem as palavras mudarem. Voltar, reabrir aba, minimizar, maximizar e mostrar a área de trabalho só rodam com outra instrução depois ou no fim. Uma palavra sozinha ("desce") nunca roda cedo. Nada que escreve, fecha, envia ou apaga entrou nessa lista.
- Pedido longo que só a IA faz (4 palavras ou mais, depois de 2 s de fala): `SteerSignal::Draft`. A IA ganha um turno para se preparar, só com o que abre ou traz para a frente (`pace::may_prepare`), e a frase pronta é feita inteira depois. Custa uma chamada a mais nesses pedidos; `"early_thinking": false` no `config.json` desliga. Se chegar mais da frase durante esse turno, ele é cancelado e recomeça com o texto completo. Falha nesse turno não é falada.
- Memória: todo turno leva `[DONE SO FAR FOR THIS REQUEST]`, inclusive as ações feitas durante o streaming. Rolagens e atalhos entram no registro de `made.rs`. Pedido deixado ou parado guarda no histórico o que já tinha sido feito. O registro continua só na memória do programa: fechar o BUA Dive apaga.
- Testado fora do Windows: `buadive-core` e `buadive-voice` em Linux, e `live`, `local`, `pace`, `made`, `guard` e `agenda` em um projeto temporário com substitutos para as partes do Windows. O projeto inteiro só passou na checagem de compilação para Windows. **Não** testado no PC, com microfone nem com a IA de verdade.
- `guard::tests::a_yes_after_the_question_is_enough` falha às vezes quando os testes rodam em paralelo, porque divide a variável `ASKED` com outros.

## Agir durante a fala (28/12/2026)

- Pedido do usuário: em "abrir este navegador Brave que já está aberto e entrar no site da Wikipédia", o Brave vem para a frente ao ouvir "Brave" e o site abre ao ouvir "Wikipédia".
- O Vosk não conhece esses nomes ("grave", "da web", "petiscos"). Por isso o modelo preciso relê a frase durante a fala (`Opening::should_check` em `capture.rs`): primeira leitura com 0,9 s de áudio, depois a cada 0,3 s de áudio novo, descansando metade do tempo que a última levou. Para após 3 leituras se a frase não pede nada, e no máximo 16 por frase.
- `portuguese.rs`: `named_thing` reduz "este navegador Brave que já está aberto" a "brave"; `ready_steps` diz o que já pode rodar; `growing_name` segura nomes que podem crescer (YouTube Music) por mais uma leitura. No meio da frase rodam abrir, pesquisar e comandos que só mudam a vista (seção de 29/12/2026).
- "Você poderia abrir" era cortado em duas instruções e impedia qualquer ação antecipada. Corrigido com `is_filler`.
- `open_url` abre no navegador citado ou já aberto (`open_in_user_browser`), que vem para a frente antes. Procurar a aba acontece uma vez só e desiste de cada janela após 1,2 s.
- Medido com 10 áudios sintéticos (3 vozes): a primeira parte saiu durante a fala em todos e a Wikipédia nos 8 que a pediam, 0,1 a 0,25 s depois da palavra neste ambiente. Teste `browser_and_site_open_during_the_sentence` com um programa que imita o Brave. Falta medir no PC e no notebook do usuário, com a voz dele e o Brave real.
- Os testes de rolagem do `dive2_loopback` precisam de uma janela em primeiro plano. Sem ela falham com "Network connection weak".

## Verificação e limites

- `target/final_check.log` registra seis WAV sintéticos com sotaque pt-BR produzidos localmente, executados no aplicativo original com adaptador. Foram 3/6 frases exatas. O carregamento ficou entre 1.851 e 2.413 ms e o processamento/finalização dos WAVs entre 519 e 1.513 ms. Esses tempos não medem a latência desde a fala real. Não houve teste com o microfone do usuário.
- `target/nativecheck.log` registra 13 testes de core e 22 de voice aprovados, incluindo o teste local normalmente ignorado, executado com `BUA_TEST_PT_PCM`. O teste usa PCM mono signed 16-bit little-endian a 16 kHz e verifica a palavra “calculadora”, além de testar reset com silêncio.
- Comparação de 27/12/2026 com 432 áudios sintéticos (54 frases, quatro vozes Piper, limpo e com ruído de 12 dB), ignorando variações como "abra/abre". Três vozes inteligíveis, erro por palavra: conjunto de comandos limpo 33,9% (Vosk) → 3,8%, com ruído 59,6% → 10,3%. Segundo conjunto, com frases fora do primeiro (os pesos foram escolhidos olhando os dois): 32,1% → 7,7% e 55,1% → 13,0%. A quarta voz é ruim até para ouvir: 41,2% → 16,4% e 63,0% → 21,2% no primeiro conjunto.
- O fluxo ao vivo foi testado em Linux com microfone virtual (pausa no meio da frase, ruído curto, modelo ausente e corrompido). O modelo também rodou numa CPU Penryn emulada, sem SSE4.2 nem AVX. Falta medir com a voz do usuário no PC dele.
- Os logs e ferramentas em `target/` são ignorados pelo Git e podem não existir em outra cópia. São evidência local, não artefatos versionados.

Na raiz do projeto, execute primeiro os comandos de ambiente da seção de compilação. Depois, no mesmo terminal, use estes testes.

```cmd
cargo test --locked -p buadive-core -p buadive-voice
set "BUA_TEST_PT_PCM=%CD%\target\calculadora.pcm"
cargo test --locked -p buadive-voice local_portuguese_stream_resets_without_replaying_words -- --ignored
target\release\buadive.exe test-stt --wav target\sample0.wav
```

O teste ignorado exige o pacote português instalado e, se a variável estiver definida, PCM válido com “calculadora”. O teste `test-stt` exige WAV compatível e o executável já compilado. Se os arquivos de teste não estiverem mais em `target/`, substitua os caminhos por amostras locais equivalentes. Para testar silêncio e reset sem PCM, deixe a variável ausente.

## Fala, pensamento adiantado e tamanho (28/12/2026)

- `buadive-core/src/speech.rs` divide a fala em partes (`parts`, `settled_parts`), separa história de pedido (`is_story`), corrige nomes (`fix_names`) e reconhece "parar tudo" e "fechar o BUA Dive". A voz manda `SteerSignal::Part` depois de duas leituras iguais ou de uma pausa.
- `buadive-agent`: `live.rs` controla o que já foi ouvido e feito, `guard.rs` é a trava de ações destrutivas, `recipes.rs` guarda o que deu certo (`recipes.json` na pasta de memória) e `ahead.rs` é a segunda IA, que só prepara e nunca aperta Enter.
- `buadive-cursor/src/reply.rs`: oito lugares na tela, mais o automático. A ferramenta do modelo é `move_reply`.
- Tamanho: `Cargo.toml` liga só os recursos usados da `rune` e do `clap`, com `opt-level="s"` e LTO completo. Voz, cursor e desenho ficam em 3. No MinGW, 93,5 MB → 39,9 MB. Não usar `CARGO_PROFILE_RELEASE_*` no GitHub, pois isso anula o perfil.
- A barra redesenha a 60 quadros só quando muda de tamanho. Trabalhando usa 30 e em silêncio usa 10.
- O laço da janela gasta 50% a 70% de um núcleo no Wine por acordar sem mensagem. Isso existe nas duas versões e não serve para medir o Windows. Use a etapa "Measure at rest" do GitHub (`.github/scripts/idle-check.ps1`), que aceita `compare_run` para comparar com outra compilação.
- Testes: `while_speaking` e os ignorados de `dive2_loopback` abrem o Bloco de Notas. Rode com `--test-threads=1`. Os de fechar exigem que não haja outro Bloco de Notas aberto, e os de rolagem exigem um aberto.
- No programa completo em Wine, com áudio artificial no microfone, "Feche o BUA Dive" encerrou o aplicativo em cerca de 1 s.

## Fechar abas, "pare" e OpenCode Go (28/12/2026, tarde)

- Sessão real: "Feche esse site" e "Feche o site" deveriam fechar duas abas, e foram enviados 11 comandos de fechar. A IA recebia o mesmo pedido com a tela nova e entendia "esse site" como a aba seguinte. O pedido pausado voltava depois de cada fala.
- Regra do usuário: cada pedido fecha uma aba e acaba. Dois pedidos fecham duas. `speech::closing` diz quantas (`None` para "todas as abas"), e `harness.rs` conta em `closed` antes de apertar a tecla, porque uma interrupção descarta o resultado.
- Nenhum pedido volta sozinho (veja a seção "Uma vez só"). Outro pedido de fechar que chega durante o primeiro espera em `Ears::more` e é feito em seguida.
- "Feche esse site", "a página" e "essa aba" rodam sem modelo. `face_page` traz o navegador para a frente antes, se outra janela estiver na frente. Ctrl+W sem pedido de fechar vira pergunta, e um pedido de uma página nunca fecha o navegador inteiro (`guard.rs`).
- "Isso, esse não precisava…" contava como "sim" para fechar. Agora o sim precisa ser curto, sem "não", e vale para uma ação só.
- `is_stop_all` aceita "Para", "Chega", "Pare de fechar…" e "Não feche mais…". "Para de tocar a música" continua indo para o player.
- Teste: `closing_tabs.rs` repete a sessão com um modelo que sempre responde Ctrl+W e um navegador de mentira. Rodar com `--ignored --test-threads=1 --skip stand_in`. No código anterior, as seis abas do teste fechavam. Não testado no Brave real nem com a voz do usuário.
- `ProviderKind::OpenCodeGo` usa a assinatura Go por HTTP, sem o CLI, que exige SSE4.2. O servidor recusa com 400 `MissingSessionID` toda conversa sem o cabeçalho `x-opencode-session`, embora liste os modelos sem ele. Por isso "Test API" agora manda uma mensagem de verdade. Regras de cada modelo em `opencode_go.rs`: esforço aceito e quem não lê imagem (Beam e Iceman).
- Uma chave do Go salva em OpenAI com o endereço `opencode.ai` é copiada para o provedor novo ao abrir o app. Essa configuração antiga também passou a funcionar.
- "No thinking" é `ReasoningEffort::Off` (`"none"` no arquivo de configuração). Vale para MiMo V2.6, Hy4, DeepSeek V4.1 Flash e GPT Luna no Go, e para Luna no Codex. Muse só desce até "Minimal". Beam, Iceman, os outros modelos do Codex e o Claude Code atual sempre pensam. `opencode_go::levels` tem a lista. Se o Go recusar "none", o pedido é repetido sem o nível.
- O esforço "Low" em MiMo e Hy4 virou "No thinking", porque eles só ligam ou desligam. "Test API" diz se o modelo pensou.
- Mensagens de recusa mostram o motivo dado pelo servidor. Não testado com uma chave real: este ambiente não alcança opencode.ai.

## Menos perguntas à IA (28/12/2026, fim da tarde)

- Queixa do usuário: respostas lentas e com muitos erros, em geral. Na sessão da manhã foram 131 perguntas ao modelo, cerca de 2 s cada, e 13 s de ações.
- `prompt.rs`: `SYSTEM_PROMPT` caiu de 25,7 mil para 7 mil caracteres. Os detalhes de cada assunto estão em `GUIDES` e vão junto do pedido só quando as palavras ou a janela da frente combinam (`guides`). O texto do sistema precisa ficar igual durante a conversa, porque mudar apaga o histórico em `byok.rs`.
- `pace.rs` reúne o ritmo. `effort` escolhe o raciocínio: pedido simples no mínimo do modelo, problema no turno anterior um nível acima, o resto no nível do usuário. Só Codex e provedores por API, porque os outros programas reiniciam para mudar de nível. Um modelo que recusar o nível fica no do usuário até o app fechar.
- Etapas aceitam `"expect":"texto|outro"`. `wait_for` (`harness.rs`) espera a promessa e o botão da etapa seguinte: 5 s depois de abrir algo, 1,2 s nos outros casos. Enquanto a página carrega, só vale o nome exato, para "Pesquisar" não cair na barra de endereço. Se não aparecer, a IA recebe a tela atual e pensa mais.
- "Pronto" logo depois de abrir algo só é aceito quando a janela certa está na frente (`landed`).
- Erro antigo: depois de um clique que falhava, `last_snap` continuava velho e a IA repetia o erro com a tela antiga. Agora a tela é lida de novo após qualquer falha.
- Durante a resposta, além de abrir coisas, já rodam cliques sem risco, texto sem Enter, rolagem e alguns atalhos (`may_start`). Não vale para telas de desenho, pedidos de fechar e frases ainda em andamento. Se uma dessas etapas falhar, o resto do plano não roda.
- Sem IA: "vai para baixo", "tem mais para baixo", "abra as duas últimas páginas que você fechou", "volta à página do X", "mostra o Discord", "abre o X de novo", "vai para a primeira aba", "minimiza tudo", "abre o WhatsApp e o Twitter".
- Medição no Windows do GitHub com um modelo simulado (0,9 s até a primeira palavra), pedido que passa por 4 telas: um passo por resposta, 5 perguntas e 6,8 s. Plano inteiro, 1 pergunta e 3,9 s. O código anterior parou no segundo botão nos dois casos. Teste: `fewer_questions.rs`, que precisa de Windows de verdade, pois o Wine não lista os botões.
- Não testado com modelos reais, no PC do usuário nem no Brave. A queda real depende de o modelo planejar tudo de uma vez.

## Uma vez só e "pare" (28/12/2026, noite)

- Regra do usuário: cada ação acontece uma única vez, e "pare" encerra de vez. Nunca voltar a criar retomada automática nem revisão que refaz o desenho.
- Sessão real das 15:20: "apague tudo e faça de novo" ficou em `pending_tasks` e voltou depois de "Apaga tudo?", "Feche o Paint", "Não quero salvar" e "Fecha o Paint", inclusive entre execuções. O Paint foi reaberto e a casa desenhada de novo.
- `agenda.rs`: saíram `Paused`, `Change::Interrupt` e a retomada. Um pedido novo substitui o anterior (`Replace`), que entra no histórico como "não retomar". "Também abre…" espera em `Ears::more` e é feito depois, uma vez.
- Saiu a "Visual Verify", que fotografava o desenho e mandava a IA corrigir. `drawn` lembra o pedido cujo desenho já está pronto, e `pace::redraws` barra desenhar, apagar ou desfazer nele. Pintar, salvar e enviar continuam valendo.
- `speech::is_stop_all` lê cada trecho da frase (`tells_to_stop`). "Não, ignoro, eu já falei para você parar" contava como história (`is_story`) e era ignorada. Uma ordem na mesma frase ("Para, abre o Discord") é pedido novo.
- A voz para em 0,4 s de silêncio quando a prévia já é um "pare" com duas palavras ou mais. "Para" sozinho espera o fim, porque pode ser "para o João". O app responde "Parei."
- "Pente" e "Pythe" depois de "feche o"/"abra o" viram Paint. "Python" não, porque existe.
- Paint: clicar em "Select" abria um menu que engolia o Ctrl+A, e nada era apagado. Retângulo dado por cantos era desenhado em (0,0) e falhava.
- Teste: `drawing_once.rs` repete a sessão com uma IA que sempre quer redesenhar. No código anterior, um pedido desenhou 5 vezes e apagou 4.

## "Pronto" só depois de ver (28/12/2026, noite)

- Queixa: a IA dizia que tinha feito e não tinha. Na sessão das 15:57, ela afirmou várias vezes que o canvas marrom estava branco e respondeu "O Paint já foi fechado" sem apertar nada. A segunda IA descreveu "canvas todo marrom", mas só entre as tarefas.
- Causa: o `done` vem no mesmo plano que os passos, escrito antes de eles rodarem. O resumo é uma previsão.
- `proof.rs` guarda a tela de antes (`Before`) e o que foi feito (`Proof`). `prove` (`harness.rs`) é chamado nos três lugares que aceitam "pronto": resposta só com `done`, `done` no fim do plano e parte de uma frase que acabou sem `done`. Todo lugar novo que encerra um pedido precisa passar por ele.
- Fechar programa: `from_windows` pergunta ao Windows se a janela ainda existe, sem IA. O resto: `ScreenEye::check` manda antes e depois à segunda IA, que responde `{"now","done","missing"}`. "Não" volta como `[YOUR EYES]`, com um nível a mais de raciocínio. Depois de 2 novas tentativas, o usuário ouve "Tentei, mas não consegui".
- Sem resposta da segunda IA em 9 s, a primeira olha a imagem ela mesma, uma vez. "Unsure" (som, área de transferência) é aceito.
- A verificação julga se foi feito, nunca se ficou bonito. Desenho que existe continua sendo feito uma vez só.
- `ScreenEye::memory` leva ao pedido seguinte o que foi visto nos últimos 5 minutos.
- "Ele não fechou", "ainda está marrom" (`speech::denies`) valem junto com o pedido anterior (`with_earlier`). Antes, a trava impediu "Don't Save", porque a frase sozinha não pedia para fechar.
- Paint do Windows 10: "Color 1" e "Color 2" ficam lado a lado, e a conta antiga era do Windows 11. "Branco" caía no botão "Color 2". `palette_grid` lê as cores na tela. Toda cor vai para "Color 1", e o Ctrl+A deixa "Color 2" branca antes, porque Delete preenche com ela.
- Paint: usar um botão da faixa prende o teclado nela, e Ctrl+A, Delete e Ctrl+Z não chegam ao desenho. O atalho agora dá o foco ao canvas antes. Confirmado no Paint do Windows Server, que tem a mesma faixa do Windows 10.
- Custo: um pedido que mexe na tela ganha uma pergunta curta à segunda IA. Só abrir coisas não ganha.
- Testes: `done_is_checked.rs` (IA que mente) e `real_paint.rs` (Paint de verdade, só no Windows).

## Compilação no Windows

O fluxo normal do projeto usa Rust MSVC e Windows SDK, conforme `README.md`. O ambiente desta sessão usa Rust GNU portátil 1.99.1 em `target/rust`, MinGW em `target/mingw64` e cache Cargo em `target/cargo-home`. Neste computador, usar `cmd.exe` para os comandos de compilação, pois PowerShell falhou na CPU. As opções de release abaixo reduzem o custo de compilação nesta máquina. Executar somente com essas ferramentas já presentes.

```cmd
set "TEMP=%CD%\target"
set "TMP=%CD%\target"
set "TMPDIR=%CD%\target"
set "PATH=%CD%\target\rust\bin;%CD%\target\mingw64\bin;%PATH%"
set "CARGO_HOME=%CD%\target\cargo-home"
set "CARGO_PROFILE_RELEASE_LTO=false"
set "CARGO_PROFILE_RELEASE_CODEGEN_UNITS=64"
set "CARGO_PROFILE_RELEASE_OPT_LEVEL=1"
cargo build --offline --locked --release -p buadive-app -j 3
```

Os diretórios temporários acima evitam o erro de permissão do GCC observado ao vincular os binários. Preserve as ferramentas e o cache antes de limpar `target/`. O executável esperado é `target/release/buadive.exe`. Verificar o resultado do comando antes de copiar ou substituir qualquer instalação. O empacotamento normal está em `scripts/package.ps1` e pressupõe PowerShell funcional.

<!-- RESULTADO_BUILD -->

## Próximos passos

1. Registrar o resultado real da build nativa e da instalação na seção acima, incluindo o caminho do executável e erros se houver.
2. Validar o executável nativo com WAVs locais e conferir transcrição final, ausência de despacho duplicado e parada. Comparar com os resultados do adaptador.
3. Com autorização e participação do usuário, medir fala real no microfone, erros e latência entre fim de fala e despacho. Ajustar VAD somente com evidência.
4. Revisar o diff e executar testes adicionais do aplicativo quando a build terminar. Preservar configuração anterior e voz inglesa para recuperação.

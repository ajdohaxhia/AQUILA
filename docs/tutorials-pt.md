<!-- Os tutoriais dentro do AQUILA. Como se lê uma linha: crates/os-app/src/help/tour.rs. As três línguas têm os mesmos passos e os mesmos {nomes}. -->

## Comece aqui

### first-beat | Sua primeira batida | 5
- win:playlist > channels :: Uma música nova pergunta como começar. Escolha {Drums} e aparece uma faixa com uma bateria. Não aparecem cartões? Clique primeiro em {New track}.
- win:rack :: Aqui estão um bumbo, uma caixa e um chimbal. Cada linha é um som, cada quadradinho é um momento. Dezesseis quadradinhos são um compasso.
- key:rack-steps > notes :: Ligue o primeiro quadradinho do bumbo. Quatro quadradinhos são um tempo.
- key:rack-step-1-5|key:rack-steps > notes 3 :: Agora os quadradinhos 5, 9 e 13 na mesma linha: um bumbo em cada tempo.
- key:transport > plays :: Pressione Reproduzir, ou a barra de espaço. A batida roda enquanto você muda.
- key:rack-step-2-5|key:rack-steps > notes 4 :: Coloque a caixa em 5 e 13, depois o chimbal em um quadradinho sim, outro não. Nada quebra: Ctrl+Z desfaz cada passo.
- key:transport > stops :: A barra de espaço interrompe a batida. Essa é uma batida, e é sua.

### first-song | De uma batida a uma música | 5
- win:playlist :: Esta é a música inteira, da esquerda para a direita. Cada linha é uma faixa, e cada bloco toca o que tem dentro.
- win:playlist > clips :: Clique em um bloco e pressione Ctrl+B: há outro depois dele. Os blocos podem ser arrastados e esticados pela borda.
- hint:New track > channels :: Clique em {New track} e escolha {Instrument}. Um baixo ou um piano combina bem com uma batida.
- key:piano-notes|win:piano > notes 4 :: As notas dele se escrevem aqui. Clique em algumas na grade, depois pressione a barra de espaço para ouvi-las com a batida.
- win:playlist > edits :: Arraste o bloco novo mais para a direita, para que ele entre mais tarde. Uma música vive do que chega e do que vai embora.
- menu:file :: Abra {File} e escolha {Save}. Salve com frequência.

### find | Encontre qualquer coisa no AQUILA | 2
- hint:Search functions (Ctrl+Shift+F) :: Você nunca precisa lembrar onde fica uma coisa. Clique na lupa, ou pressione Ctrl+Shift+F, e escreva o que quer fazer.
- - :: As palavras funcionam em inglês e na sua língua, em qualquer ordem: reverb, dividir, metrônomo. Enter faz na hora.
- key:browser|win:browser :: Aqui do lado estão seus sons, os instrumentos e os efeitos. Pesquise no alto, depois arraste para a música o que você gostar.
- menu:help :: Deixe o ponteiro sobre um controle e ele diz o que faz. O guia inteiro está em {Help} e não precisa de internet.

### export | Envie sua música para alguém | 3
- menu:file :: Abra {File} e escolha {Export audio...}.
- - :: {Easy} dá um MP3 para mensagens e um WAV de 24 bits para todo o resto. Escolha um, ou os dois.
- - :: O AQUILA grava a música inteira, mais rápido do que ela toca.
- - :: Ouça uma vez no seu celular. O que falta ali falta para a maioria das pessoas que vão ouvir.

## Gravar

### sound-card | Conecte suas caixas e seu microfone | 4
- key:audio-device :: Escolha aqui o que você usa para ouvir: fones, caixas de som ou uma interface de áudio.
- key:audio-buffer :: Este é o atraso. Pequeno para tocar e cantar, maior se você ouvir estalos.
- key:midi :: Um teclado com cabo USB aparece nesta página. Ligue-o e aperte uma tecla para experimentar.
- - :: É só isso. O AQUILA lembra para a próxima vez.

### record-voice | Grave sua voz | 5
- hint:New track > tracks :: Clique em {New track} e escolha {Record}. Na lista que abre, escolha a entrada do seu microfone.
- hint:Arm this track for recording, then press Play. Right-click to choose an audio input.|win:playlist :: O R vermelho diz que a faixa está pronta. Fale: o nível deve mexer, sem nunca chegar ao fim.
- hint:Recording lead-in (Ctrl+P) - right-click for count-in or pre-roll :: Com isso ligado, o AQUILA conta antes de gravar, para você entrar no tempo.
- key:transport > plays :: Coloque os fones, para o microfone não ouvir a música. Pressione Reproduzir e cante.
- key:transport > stops :: A barra de espaço interrompe. O que você cantou fica na faixa como um bloco.
- win:playlist :: Não gostou? Volte ao começo e cante de novo. Todos os takes ficam guardados, e você escolhe as melhores partes depois.

### best-takes | Escolha o melhor entre vários takes | 4
- key:track-menu|win:playlist :: Clique com o botão direito no cabeçalho da faixa, depois em {Clips and takes} e em {Create take lanes / comp}.
- key:comp|win:playlist :: Pressione G para a ferramenta de comping e arraste sobre a parte de que você mais gosta em cada take.
- win:playlist :: As partes escolhidas formam uma voz só. Ouça as emendas e mova-as para onde você respira.
- - :: Os outros takes ficam por baixo. Você pode mudar de ideia daqui a um ano.

### tune-voice | Afine uma voz | 4
- key:vocal|win:playlist :: Uma faixa com voz tem um pequeno microfone. Clique nele, e as notas que você cantou se abrem abaixo da faixa.
- - :: Cada bloco é uma das suas notas. Arraste-o para cima ou para baixo até a linha onde ele pertence.
- - :: {Correct} coloca todas na tonalidade da música. Um pouco menos do que todas soa mais humano.
- - :: A gravação em si nunca muda. Desligue a afinação e sua voz fica do jeito que era.

### keyboard | Toque um instrumento e grave | 4
- hint:New track > channels :: Clique em {New track}, escolha {Instrument} e pegue um que você gostaria de tocar.
- run:Computer MIDI keyboard :: Toque em um teclado MIDI. Sem um, ligue isso e as letras do computador tocam notas.
- key:record :: Enquanto este botão estiver vermelho, as notas que você toca ficam guardadas. Um instrumento novo o liga sozinho.
- key:transport > plays :: Pressione Reproduzir e toque junto. A barra de espaço interrompe.
- key:piano-notes|win:piano :: Aqui está o que você tocou. Arraste uma nota errada até a linha certa. {Apply}, abaixo de {Quantize}, põe as atrasadas no tempo.

## Escrever

### melody | Desenhe uma melodia | 5
- win:piano :: As notas agudas ficam em cima, as graves embaixo, e o tempo vai para a direita.
- key:piano-notes > notes 3 :: Clique na grade para colocar uma nota. Arraste-a para mover e puxe a borda para alongá-la.
- key:transport > plays :: Pressione Reproduzir e escreva enquanto ele roda. É o jeito mais rápido de ouvir o que combina.
- hint:Choose piano roll key & hint:Choose piano roll scale & hint:Shows which rows belong to the scale|key:chords :: Não sabe quais notas combinam? Escolha aqui um tom e uma escala e marque {Highlight it}: as linhas que combinam ficam mais claras.
- key:piano-expression :: As barras na parte de baixo são a força com que cada nota é tocada. Umas diferentes das outras soam mais como uma mão.

### chords | Escreva acordes sem teoria | 4
- key:chords :: Isso abre uma página com todos os acordes que cabem na sua tonalidade. Alt+P faz o mesmo.
- - :: Clique em um cartão para escolher um acorde e ouça. Coloque três ou quatro em seguida.
- - :: Toque o rascunho com a música enquanto você o muda. Ainda não há nada escrito.
- - :: {Insert notes} põe os acordes no editor de notas como notas comuns, para você mover.

### chop | Fatie uma amostra | 4
- key:browser|win:browser :: Encontre um loop ou um trecho de um disco e arraste para a música.
- win:playlist :: Clique com o botão direito nele, depois em {Time / stretching} e em {Slice at transients…}. O AQUILA encontra cada golpe.
- win:playlist :: Cada pedaço agora é um bloco à parte. Mova-os, deixe alguns de fora, toque-os em outra ordem.
- - :: Para tocar os pedaços em um teclado, escolha {Audio processing} e {Send source to ML Chop}: cada pedaço tem uma tecla.

### loop-tempo | Use um loop na velocidade certa | 3
- win:playlist :: O primeiro loop que você solta em uma música nova dá a ela a velocidade e a tonalidade.
- key:stretch :: Com isso ligado, puxe a borda de um loop e ele fica mais longo sem mudar a altura.
- win:playlist :: {Detect tempo and key}, ao clicar com o botão direito em um loop, diz o que encontrou. {Fit to the song} faz o resto.

### players | Deixe os outros tocarem com você | 4
- key:track-menu|win:playlist :: Clique com o botão direito no cabeçalho de uma faixa, depois em {ML Arranger} e em {Add drummer}. O baterista segue o que está nela.
- - :: Há também um baixista, e um para teclas, sintetizador e guitarra. Eles seguem seus acordes.
- hint:Open Arranger generator :: Esta é a sala deles: escolha um estilo, mova as seções e desenhe quanta energia cada uma tem.
- - :: O que eles tocam são notas comuns. Mude-as, ou dê a elas outro som.

### stuck | Quando você não sabe como continuar | 3
- run:What now? :: O AQUILA olha a sua música e coloca três ideias na mesa. Primeiro vem o que falta. Em uma música vazia, são jeitos de começar.
- - :: Clique em uma ideia para ouvi-la e compare {With it} e {Without it}. As duas têm o mesmo volume: só os seus ouvidos decidem.
- - :: {Keep it} coloca a ideia na sua música, e três ideias novas nascem do que há ali. Um único Desfazer a tira de novo.
- - :: Caminho errado? {Hear how it was…} fica no mesmo menu da Playlist: ali você ouve a música como era e traz de volta o que era melhor.

### study | Aprenda com uma música de que você gosta | 4
- run:How is it made?… :: Escolha uma música do seu disco. O AQUILA a ouve e mostra as partes dela, as parecidas da mesma cor.
- - :: Clique em uma parte para ouvi-la. A linha mostra quanto cada compasso está cheio: ouça o que acontece logo antes do refrão.
- - :: Abaixo você vê quando entram os graves, o ritmo, os médios e os agudos. Poucas músicas começam com tudo de uma vez.
- - :: {Lay its plan in the Playlist} escreve as partes dela sobre os seus compassos, com blocos vazios para preencher. O que volta é um só padrão: você escreve uma vez.

## Mixar

### balance | Faça tudo caber junto | 5
- win:mixer :: Cada tira é uma faixa. Abaixe todas elas e comece pela que mais importa.
- key:mixer-level :: Isso é o quanto o som está alto. Suba primeiro a voz ou a bateria, e o resto ao redor delas.
- hint:Solo; Alt-click solo with inputs|hint:Solo track (with Alt: the whole group) :: S toca uma faixa sozinha. Use para achar um defeito, nunca para decidir o volume de uma coisa.
- win:mixer :: Dois sons no mesmo lugar se escondem. Leve um deles um pouco para a esquerda e o outro para a direita.
- key:transport :: Agora ouça bem baixinho. O que você ainda ouve é o que fica na frente.

### effects | Adicione um efeito | 3
- hint:Add an effect|key:effect-slot > effects :: Clique em um lugar vazio na tira e escolha um efeito: um eco, um compressor, um equalizador.
- - :: A janela dele abre. Comece por uma predefinição da lista no alto e gire um botão por vez.
- - :: Ouça com o efeito e depois sem ele, no mesmo volume. Mantenha só se sentir falta dele.

### ears | Melhor 1 ou 2? | 3
- win:mixer :: Clique com o botão direito em uma tira e escolha Melhor 1 ou 2? A música toca e abre uma janela com dois discos.
- - :: Aperte o que está tocando: uma voz, uma bateria, um baixo. Os dois discos se revezam. Eles têm o mesmo volume, só o som muda.
- - :: Aperte This one embaixo do disco de que você gosta mais. Se não ouvir diferença, diga: isso também ajuda.
- - :: Depois de doze respostas, ele mostra o que você gosta. Before e After comparam com o som de antes.

### reverb | Uma sala para todos | 4
- win:mixer :: Em vez de um reverb em cada faixa, uma tira tem o reverb e as outras mandam som para ela.
- hint:Add more tracks|win:mixer :: Crie uma tira nova aqui e ponha um reverb nela.
- key:mixer-send|win:mixer :: Escolha uma faixa e clique na seta embaixo da tira com o reverb. O botão pequeno ali é o quanto vai.
- - :: O que está longe recebe mais, o que está perto recebe menos. Só isso já dá profundidade a uma música.

### duck | Abra espaço para o bumbo | 3
- win:mixer :: Quando o bumbo e o baixo tocam juntos, um deles tem que dar lugar por um instante.
- key:mixer-send|win:mixer :: Escolha a tira do bumbo. Depois clique com o botão direito na seta embaixo do baixo e escolha {Quick Sidechain}.
- key:transport :: Pressione Reproduzir. O baixo recua a cada bumbo, e os dois ficam claros.

### assistants | Peça ajuda a um assistente | 4
- hint:Mix Assistant|win:mixer :: {Mix Assistant} escuta cada faixa e propõe níveis, panorama e uma limpeza de leve.
- - :: É um começo, não um juiz. Cada fader que ele mexe é seu para mexer de novo, e Ctrl+Z desfaz o trabalho dele.
- key:master-assistant :: No fim, este deixa a música inteira tão alta e tão cheia quanto as que você conhece.
- - :: Compare com e sem ele, no mesmo volume. Mais alto sempre parece melhor, e muitas vezes não é.

## No palco e com os outros

### karaoke | Cante com o Karaokê | 3
- run:Karaoke with Autotune :: Abra o palco e solte uma música nele. O AQUILA tira o cantor, encontra a tonalidade e abre seu microfone.
- - :: As palavras passam grandes no meio. Sua voz volta na hora, e afinada se você quiser.
- - :: {Just sing} não precisa de música: toque a música em um celular, e o palco entrega o microfone com o eco.

### stems | Separe uma música em partes | 4
- hint:New track :: Clique em {New track} e escolha {Split song}, depois uma música sua.
- - :: Escolha as partes que quer: voz, bateria, baixo e o resto. Na primeira vez, o AQUILA pede para baixar o modelo que faz isso.
- win:playlist :: Cada parte é uma faixa à parte. Silencie a voz e você tem a base.
- - :: Para praticar, use a velocidade e a tonalidade no alto: mais devagar, ou onde sua voz se sente em casa. A música continua como está.

### live | Toque ao vivo | 4
- run:Live... :: Esta é a sua tela para o palco. As teclas tocam o instrumento que você tinha escolhido. Aperte o sinal de mais e adicione outro: agora eles soam juntos.
- - :: Arraste uma ponta de uma barra colorida acima do teclado. Cada mão pode ter o seu próprio instrumento.
- - :: {+ Sound} cria o próximo som da música, e as setas passam de um para o outro. As notas que você ainda segura continuam soando.
- - :: Os botões redondos no topo silenciam em um instante os microfones, a base ou tudo. Experimente antes de precisar deles.
- - :: Passe por todo o repertório uma vez em casa, com os mesmos cabos e as mesmas caixas de som.

### phone | Use seu celular como controle remoto | 3
- run:Remote... :: Seu celular pode iniciar, parar e gravar: prático quando o microfone está em outra sala.
- - :: Ligue, escaneie o código e digite os seis dígitos no celular. Depois confirme no computador.
- - :: Ninguém entra sem isso, e desligar encerra todas as sessões.

### memory | Recupere o que você acabou de tocar | 3
- run:Memory... :: Tocou algo bom e não tinha apertado Gravar? Isso guarda os últimos minutos para você.
- - :: Ligue uma vez. Nada vai para o disco até você pegar um pedaço.
- - :: Puxe as alças ao redor da parte boa, e ela vira um bloco na sua música.

### looks | Deixe o AQUILA com a sua cara | 3
- key:theme :: Escolha como o AQUILA se parece. Nada nas suas músicas muda.
- menu:view :: {Simple mode}, em {View}, esconde o que uma primeira música não precisa. Desligue quando quiser tudo.
- key:controls :: Cada tecla e cada roda pode fazer outra coisa. Mude o que suas mãos esperam.

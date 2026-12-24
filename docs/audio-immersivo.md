# Audio immersivo e scambio ADM BWF

Il modello distingue i canali fissi di un letto dagli oggetti che si muovono. Un programma può combinarli. La [guida ITU-R BS.2388-7, casi UC1.5 e UC1.6](https://www.itu.int/dms_pub/itu-r/opb/rep/R-REP-BS.2388-7-2026-PDF-E.pdf) descrive i due casi di oggetti e contenuto misto. I capitoli 5 e 9 dell’allegato 1 di [ITU-R BS.2076-3](https://www.itu.int/dms_pubrec/itu-r/rec/bs/R-REC-BS.2076-3-202502-I!!PDF-E.pdf) descrivono gli elementi ADM e i loro tempi.

## Regole consultate per il master

Le tabelle qui sotto appartengono al Dolby Atmos Master ADM Profile 1.1. I riferimenti seguono i [controlli pubblici di MediaArea](https://mediaarea.net/Specs/Dolby_Atmos_Master_ADM_Profile). Il PDF 1.0 e il testo completo 1.1 sul sito di supporto non erano accessibili durante la verifica.

| Tema | Vincolo | Fonte |
| --- | --- | --- |
| Canali fissi | Il letto 7.1.2 segue l’ordine L R C LFE Lss Rss Lrs Rrs Lts Rts. Il 7.1.4 e il 9.1.6 servono all’ascolto e non figurano tra i letti ammessi. | [Tabella 2-21](https://mediaarea.net/Checks/Adm_audioChannelFormatIDRefOrder_NotPermitted) |
| Limiti | Un programma, fino a 128 canali, 118 oggetti dinamici e 64 letti. Letti e oggetti insieme occupano al massimo 123 elementi audioObject. Ogni canale del letto occupa un canale del file. | [Tabelle 2-2 e 2-3](https://mediaarea.net/Checks/Adm_ElementCount_MoreThanMaximum), [2-20 e 2-24](https://mediaarea.net/Checks/Adm_SubelementCount_MoreThanMaximum) |
| Audio | Il profilo ammette 48 e 96 kHz a 24 bit. Il percorso di scrittura usa 48 kHz. I dati della traccia devono coincidere con il blocco fmt. | [Tabella 2-29](https://mediaarea.net/Checks/Adm_AttributeValue_NotPermitted) |
| Spazio | Le tre coordinate cartesiane sono obbligatorie. Ogni asse degli oggetti va da −1 a +1. I canali fissi usano le etichette RC e le posizioni della stanza. Gli angoli di monitoraggio non sostituiscono queste coordinate. | [Tabelle 2-13, 2-14 e 2-15](https://mediaarea.net/Checks/Adm_ElementValue_NotPermitted) |
| Grandezza | Larghezza, altezza e profondità si omettono insieme oppure hanno lo stesso valore tra zero e uno. | [§ 2.5](https://mediaarea.net/Checks/Adm_widthHeightDepth_MissingOne) |
| Identificativi | AP e AC hanno contatori distinti da 1001 esadecimale. AS e AT condividono il numero della traccia, con suffisso 01 per AT. Ogni blocco parte dal numero 1 nel suo canale. Un letto riserva tanti numeri AO quanti sono i suoi canali. Gli oggetti iniziano da 100b o dopo i numeri già occupati. | [Tabelle 3-2, 3-3 e 3-4](https://mediaarea.net/Checks/Adm_AttributeValue_NotPermitted) |

## Da verificare

- **Durata dei blocchi.** La tabella 2-15 fissa la durata della transizione a zero per il primo blocco e a 0,005208 secondi per quelli successivi. La transizione deve stare nel blocco secondo ITU-R BS.2076-3, allegato 1, § 9.3, pagina 59. A 48 kHz servono quindi almeno 250 campioni per contenerla. Resta da confermare un eventuale minimo autonomo per il primo blocco e per le altre frequenze.
- **Metadati aggiuntivi.** Il [supplemento 6 di EBU Tech 3285, § 2, pagina 6](https://tech.ebu.ch/docs/tech/tech3285s6.pdf) descrive la struttura di `dbmd`. Non stabilisce se il profilo per i master lo richieda. Va verificato anche come scambiare le preferenze di ascolto in cuffia con lettori esterni.
- **Compatibilità.** Per confermare la conformità completa servono il testo integrale del [profilo 1.1](https://professionalsupport.dolby.com/s/article/Dolby-Atmos-ADM-Profile-specification?language=en_US) e una prova con un lettore indipendente. La rilettura interna verifica il percorso di scambio supportato.
- **Ascolto.** Verificare in cuffia la percezione di altezza e distanza. Le attenuazioni relative dei tre modi e le sfumature durante i movimenti sono scelte di ascolto. Il modello analitico è descritto nei commenti di binaural.rs.
- **Disposizioni.** Verificare con i monitor reali gli angoli e l’ordine 7.1.2 e 9.1.6 derivati da ChannelFormat. La riduzione a 5.1 è una scelta locale. Per il master scambiare le coppie laterali e posteriori del monitor 7.1.2 e usare Lts e Rts in alto.

## Limiti dello scambio

Il lettore ADM confronta il testo con quello rigenerato. Rifiuta anche XML equivalenti con spaziatura diversa. La scrittura prevede un solo letto stereo, 5.1, 7.1 o 7.1.2 seguito dagli oggetti mono. Il primo punto deve essere a zero. I tempi sono arrotondati al microsecondo. Si salvano i punti con le transizioni della tabella 2-15. Tra punti distanti il movimento può differire dall’interpolazione lineare dell’editor. Il modo cuffia resta nel progetto e alla rilettura torna spento. Il contenitore accetta fino a 64 MiB di XML e scrive i campioni a blocchi.

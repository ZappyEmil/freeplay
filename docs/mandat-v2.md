# Mandat V2

Skrevet 22. desember 2026, etter gjennomgang av V1.

## Problemet

En spiller lurer ikke på hvor mye RAM som er i bruk. Spilleren lurer på **om spillet får plass, hva som må vekk hvis det ikke gjør det, og hva som holdt igjen da det hakket.** V1 målte riktig, men lot brukeren stille inn RAM og skjermminne med glidebrytere og regne ut svaret selv.

## Svaret

Én reise i tre ledd, med samme bilde hele veien:

1. **Før:** Velg et installert spill. Se det som en brikke som enten får plass i hullet eller stikker utenfor.
2. **Under:** Spillrom kjenner igjen spillet og måler i bakgrunnen.
3. **Etter:** Én setning om hva som satte grensen, og hva som hjelper. Målingen blir behovet neste gang, så anslag byttes ut med fakta.

## Vurdert på nytt fra V1

| V1 | V2 | Hvorfor |
|---|---|---|
| Seks menypunkter | Fire: Klar, Apper, Disk, Økter | Plan var en omvei. Tiltak hører hjemme der funnet er |
| Direct3D 12, 100 MB skjermminne | Tegnes av prosessoren, 0 MB skjermminne | Et verktøy som skal gi plass, bør ikke ta den |
| Travleste kjerne | Travleste tråd i spillet | Windows flytter tråder mellom kjerner. Kjernen skjuler flaskehalsen |
| Sidefilen er et fast tak | Tar med plassen Windows kan utvide den til | V1 kunne melde mangel som ikke fantes |
| Kan foreslå å lukke Steam for et Steam-spill | Butikken til valgt spill er fredet | Feil råd |
| Bare lesing | To avgrensede handlinger | Se under |

## Hvorfor V2 kan handle, og hvor grensen går

V1 var skrivebeskyttet fordi verdien av råd måtte vises før risikoen ved handling ga mening. Rådene holder nå, og uten handling må brukeren gjøre jobben to ganger. V2 får derfor nøyaktig to inngrep, begge etter bekreftelse:

- **Be en app lukke seg.** Samme beskjed som krysset i vinduet. Appen kan spørre om lagring og si nei. Aldri tvang. Virkningen måles etterpå, og appen kan åpnes igjen.
- **Flytte en gjenskapbar mappe til papirkurven.** Bare mapper som kjennes igjen på innholdet rundt. Kan gjenopprettes. Aldri permanent sletting.

Alt som kan endre noe utenfor Spillroms egne filer, ligger i `src/act.rs`. En test stopper bygget hvis slike kall dukker opp andre steder.

## Forkastet

- **RAM-tømming, registerrens, tjenestetriks, prioritetstriks:** flytter problemet eller gir ingen målbar effekt.
- **FPS-måling:** krever administrator eller egen brukergruppe. Spillrom sier heller hva det ikke vet.
- **Overlegg i spillet:** risiko med anti-juks, og enda noe som tegner over spillet.
- **Poengsum:** kan ikke etterprøves.
- **Automatisk opprydding:** brukeren skal se hva som skjer.

## Uttrykk

«Spillrom» er også klaringen mellom to deler. Formspråket er derfor en måltegning: opptatt plass er massive brikker, ledig plass er et tomt hull med målsatt bredde. Spillet er det eneste som har farge.

## Ferdig når

- ZIP-en virker fra en ny mappe uten verktøykjede, og inneholder ingen private stier eller data.
- Hele reisen er klikket gjennom i den pakkede exe-en, og begge inngrep er prøvd på syntetiske mål.
- Alle visninger er sett på flere størrelser, skaleringer og tilstander, på norsk og engelsk.
- Eget forbruk er målt og sammenlignet med V1.

# Mandat: Spillrom

Skrevet 22. desember 2026. Arbeidsnavn: **Spillrom** (rom til å spille, og slingringsmonn).

## Målet, etter å ha utfordret det

Bestillingen var en «gaming optimizer». De fleste slike verktøy tømmer RAM, stopper tjenester og viser en poengsum. Å tømme ventelisten (standby) kaster diskbuffer som Windows uansett gir fra seg ved behov. Det gir et penere tall, ikke mer ytelse.

Spillrom skal i stedet svare på tre spørsmål:

1. **Hva bruker opp maskinen akkurat nå?** Per app, ikke per prosess, og med en ærlig restpost.
2. **Er det plass til det jeg skal gjøre?** Målt mot et konkret behov, for eksempel et spill.
3. **Hva er det minste jeg må gjøre for å få plass?** Som en plan med anslag, uten at noe utføres.

## Funn på denne maskinen (målt uten admin)

| Måling | Verdi | Betydning |
|---|---|---|
| Ledig RAM | 16–18 av 31,1 GB | RAM er ikke full nå |
| Commit | 30,9 av 54,1 GB | Reservert minne er nær fysisk RAM. Oppgavebehandling viser dette lite tydelig |
| Sum privat commit, alle prosesser | 21,5 GB | Ca. 9 GB av commit kan ikke knyttes til en prosess. Kjernepooler er ca. 3,2 GB av dette |
| VRAM i bruk uten spill | 3,8 av 16 GB | dwm 1,5 GB, Steam 0,6, Chrome 0,5, Discord 0,4 |
| Største appfamilier (commit) | node 2,4, Orca 2,4, Chrome 2,0, Steam-web 1,8, Overwolf 1,2, Corsair CPU-ID 1,1 | Mange små prosesser skjuler store apper |
| Ledig disk | C: 28 av 237 GB, E: 244 av 893 GB | C: er den reelle flaskehalsen |
| Prosesser uten lesbar sti | 168 av 416, senere 2 av 384 | En ekstra lesemetode fant resten. De siste vises som ukjente, ikke skjult |

Tallene er øyeblikksbilder og varierer.

## Hva som finnes, og hva som mangler

Dette bygger på generell kjennskap til verktøyene. De er ikke installert eller testet her.

| Verktøy | Låner | Mangler for dette formålet |
|---|---|---|
| Oppgavebehandling | Rask oversikt, appgruppering | Forklarer ikke commit eller hva som har endret seg |
| Resource Monitor / RAMMap | Fordeling av fysisk minne | Krever fagkunnskap. RAMMap krever admin |
| Process Explorer | Prosesstre og detaljer | Ingen vurdering av hva som betyr noe |
| WizTree / TreeSize | Treemap | Skiller ikke gjenskapbart fra uerstattelig. WizTree leser MFT raskt, men det krever admin |

## Produktet i V1

- **Nå:** RAM, commit, VRAM, CPU og disk som regnskap. Hver post er forklart, og resten vises som «ikke forklart».
- **Apper:** Prosesser samlet i familier, sorterbare på RAM, commit, VRAM, CPU og disk-I/O. Prosesser uten tilgang markeres.
- **Plass til spill:** Velg et behov (RAM, VRAM, disk). Appen viser margin eller underskudd og foreslår færrest mulig apper å lukke.
- **Økt:** Mål mens du spiller, også når vinduet er skjult. Etterpå vises toppene, hva som forstyrret og hvilke apper som vokste. Målingen kan brukes som behov i *Plass til spill*.
- **Disk:** Skrivebeskyttet skann med treemap. Funn merkes *kan gjenskapes* (`node_modules`, `target`, cache), *se på selv* eller *Windows*. En lagret referanse viser hva som har vokst.
- **Plan:** Samler tiltak med anslått gevinst, usikkerhet, konsekvens og hvordan de angres. Merket «Forhåndsvisning». Kan eksporteres som tekst.

Bevisst utelatt: RAM-tømming, tjenestetriks, registertriks, «boost»-knapp, poengsum og FPS-løfter.

## Sikkerhetsregler

- Koden inneholder ingen funksjon for sletting, prosessavslutning eller systemendring. En test søker etter forbudte API-er i kildekoden.
- Prosesser åpnes bare med begrensede leserettigheter. Appen ber aldri om admin.
- Ingen nettverksavhengigheter eller telemetri.
- Skanning følger ikke lenker (reparse points) og laster ikke ned skyfiler.
- Appen skriver bare når brukeren selv lagrer en rapport, plan eller referanse.
- Tester av filoperasjoner bruker syntetiske mapper i prosjektet.

## Teknologivalg

| GUI | Vurdering |
|---|---|
| **egui/eframe (valgt)** | Ren Rust. Egner seg for tette, levende data og egentegnede grafer. Har innebygd skjermbilde og `egui_kittest` for UI-tester. Ulempen er at standardutseendet må designes bort, og at tomgangsbruk må styres med sjelden opptegning |
| Slint | God deklarativ modell. Treemap og tette tabeller krever mer egen kode, og lisensen må vurderes |
| iced | Ryddig arkitektur, men tyngre for mange små interaktive flater |
| GPUI | Sterkt visuelt, men mindre økosystem og mer risiko i en V1 |
| Tauri | Ikke Rust-native UI. WebView2 legger til prosesser og minne, uheldig i et måleverktøy |

Vurderingen bygger på dokumentasjon og erfaring, ikke egne ytelsestester.

**Tegning:** Direct3D 12 gjennom wgpu. Første versjon brukte OpenGL og viste et hvitt vindu ved vanlig start på denne PC-en, selv om de interne skjermbildene var riktige. Årsaken i OpenGL ble ikke funnet. Innebygd grafikk ble også målt: 30 MB mindre skjermminne på spillkortet, men rundt 90 MB mer RAM. Derfor brukes hovedkortet.

**Eget forbruk (målt):** ca. 120 MB RAM i arbeidssett, 100 MB skjermminne og 0,5 % av én prosessortråd. Det er mer minne enn ønsket for et måleverktøy, og grafikklaget er trolig hovedårsaken.

**Målinger:** Win32 direkte (`GlobalMemoryStatusEx`, `GetPerformanceInfo`, prosess-API-er) og PDH-tellerne «GPU Process Memory», «GPU Adapter Memory» og «GPU Engine». GPU-tellerne er bekreftet lesbare uten admin her.

## Verktøykjede

PC-en hadde verken `cargo`, `rustc`, brukbar C-linker eller Windows SDK. Emil godkjente 22. desember 2026 en portabel løsning i prosjektmappen: Rust 1.100.1 `gnullvm` og llvm-mingw 20261215, begge kontrollert mot SHA-256. Ingen admin, PATH, register eller Visual Studio. Den tar 1,8 GB og fjernes ved å slette `.toolchain/`.

Konseptbilder ble ikke laget. Designet ble i stedet prøvd ut direkte i appen og rettet etter skjermbilder.

## Ferdig når

1. `spillrom.exe` starter ved dobbeltklikk uten admin og viser ekte målinger.
2. Tallene er sammenlignet med Windows' egne tellere.
3. Enhetstester, UI-tester og søket etter forbudte API-er består.
4. Hver visning er kontrollert på skjermbilde i minst to vindusstørrelser.
5. Appens eget CPU- og minnebruk er målt.
6. README forklarer start, begrensninger og hva som ikke er verifisert.

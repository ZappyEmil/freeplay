# Spillrom

Viser hva som bruker opp PC-en, om det er plass til et spill, og hva som er det minste du må gjøre for å få plass. Skrevet i Rust for Windows 11.

**Programmet leser bare.** Det sletter ikke filer, avslutter ikke prosesser, tømmer ikke minne og endrer ingen innstillinger. Det ber ikke om administrator og bruker ikke nettverk.

## Start

Dobbeltklikk `dist\spillrom.exe`. Filen er usignert, så Windows kan vise en advarsel hvis den flyttes via nett eller e-post.

| Visning | Svarer på |
|---|---|
| Nå | Hva bruker RAM, skjermminne, reservert minne og disk akkurat nå? |
| Apper | Hvilke apper står bak? Prosesser er samlet under appen som startet dem |
| Plass til spill | Er det plass, og hva er det minste jeg må lukke? |
| Økt | Hva brukte spillet, og hva forstyrret mens jeg spilte? |
| Disk | Hva fyller disken, hva kan gjenskapes, og hva har vokst siden sist? |
| Plan | Tiltakene du har valgt, med følge og hvordan de angres. Kun forhåndsvisning |

Tastene 1 til 6 bytter visning.

En god rutine: start en økt, spill, stopp økten, bruk målingen som behov i *Plass til spill*, og legg forslaget i planen.

Rapporter og referanser lagres i `dist\rapporter`, og bare når du trykker på en lagreknapp. De kan inneholde app- og mappenavn.

## Bygg

Verktøyene ligger i `.toolchain\` i denne mappen. Ingenting er installert globalt.

```powershell
.\bygg.ps1          # bygger dist\spillrom.exe
.\bygg.ps1 test     # kjører testene
```

`target\` og `.toolchain\` kan slettes når som helst. Programmet virker uten dem, men `.toolchain\` må hentes på nytt for å bygge.

## Slik skal tallene leses

- **RAM per app** er minnet appen bruker alene. Delt minne ligger i «Uten kjent eier».
- **Filbuffer** er ledig minne i praksis. Windows gir det fra seg ved behov, derfor finnes det ingen knapp for å tømme det.
- **Reservert minne** er det programmene har fått løfte om fra RAM og sidefil samlet. Blir det fullt, krasjer programmer selv om RAM ser ledig ut.
- **VRAM per app** kan telle samme minne to ganger når apper deler det. Søylen skaleres da til totalen.
- **Gevinster** i planen er anslag. Apper kan starte seg selv igjen, og lukket minne kan bli brukt av andre.

## Begrensninger

- Noen mapper kan ikke leses uten administrator. De vises som «Ikke lesbart».
- Virtuelle skydisker, som Google Drive, vises ikke. Skyfiler som ikke er lastet ned, telles ikke som brukt plass.
- Programmet måler ikke bilder per sekund og lover ingen ytelsesøkning.
- Nivåene i *Plass til spill* er grove utgangspunkt, ikke krav fra bestemte spill.

## Ikke verifisert

- Bruk mens et ekte spill kjører. Økt er testet med oppdiktede data og med korte målinger uten spill.
- Fullt skann av E:.
- Andre PC-er, skjermkort, flere skjermer og andre skaleringer enn på denne maskinen.

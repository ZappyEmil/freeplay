<img src="docs/images/icon.png" width="72" alt="">

# Freeplay

**Er det plass til spillet?** Freeplay er et lite Windows-program som viser om et spill får plass på PC-en akkurat nå, hvilke få apper du må lukke hvis det ikke gjør det, og hva som holdt igjen etter at du har spilt.

[English version](README.md)

![Spillet er tegnet som en brikke i RAM og skjermminne, med plassen til overs målsatt under](docs/images/klar.png)

## Hva det gjør

**Før.** Velg et spill du har installert. Freeplay tegner det som en brikke i RAM og skjermminne. Stikker det utenfor, er de færreste appene som gir plass allerede merket. Du bestemmer, Freeplay ber dem lukke seg, og så måles virkningen.

**Mens du spiller.** Minimer vinduet. Freeplay kjenner igjen spillet og måler én gang i sekundet. Det tegner ikke over spillet og rører det ikke.

**Etterpå.** Én setning om hva som satte grensen, og hva som hjelper. Målingen erstatter anslaget neste gang.

![En økt der skjermminnet var fullt 41 % av tiden](docs/images/okt.png)

Det finner også ut hva som fyller en disk, og skiller det som kan lages på nytt fra det du må vurdere selv.

Bildene viser oppdiktede data. Prøv det samme med `freeplay.exe --demo`.

## Last ned

Last ned ZIP-en fra utgivelsessiden, pakk den ut og åpne `freeplay.exe`. Det er ingen installasjon. Laget for 64-bit Windows 11. Det bør også virke på Windows 10 fra versjon 1809, men det er ikke prøvd.

**Windows vil trolig advare deg.** Programmet er ikke signert, så SmartScreen kjenner det ikke. Ikke klikk deg forbi en slik advarsel av gammel vane. Sammenlign SHA-256 på utgivelsessiden med `Get-FileHash` først, eller [bygg det selv](CONTRIBUTING.md).

## Hva det ikke gjør

- Tømmer ikke RAM, rensker ikke registeret, stopper ikke tjenester. Det flytter problemet eller gir ingen målbar effekt.
- Tvinger ingen app til å lukke seg. Den får samme beskjed som når du trykker på krysset, og kan si nei.
- Sletter ingenting for godt. Bare gjenkjente byggemapper og pakkecacher kan flyttes til papirkurven.
- Viser ikke bilder i sekundet. Windows krever utvidede rettigheter for det, og Freeplay ber ikke om dem.

Freeplay har ingen nettverkskode og ingen telemetri. Egne filer ligger i `%LOCALAPPDATA%\Freeplay`. Slett den mappen og programmet, så er alt borte.

[Slik måler det](docs/how-it-measures.md) (engelsk). Lisens: [MIT](LICENSE-MIT) eller [Apache-2.0](LICENSE-APACHE), etter eget valg.

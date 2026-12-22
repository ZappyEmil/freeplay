FREEPLAY

Shows whether a game fits on your PC, what is in the way, and what held it back.
Viser om et spill får plass på PC-en, hva som er i veien, og hva som holdt igjen.


START

Unpack the ZIP and open freeplay.exe. Nothing is installed.
Pakk ut ZIP-en og åpne freeplay.exe. Ingenting installeres.

To look around first without your own data:  freeplay.exe --demo
Vil du se deg om uten egne data:             freeplay.exe --demo

Made for 64-bit Windows 11. Should run on Windows 10 from version 1809, but that is untried.
Laget for 64-bit Windows 11. Bør virke på Windows 10 fra versjon 1809, men det er ikke prøvd.


IF WINDOWS WARNS YOU / HVIS WINDOWS ADVARER

The program is not signed, so Windows does not know who made it and may show a blue
"Windows protected your PC". That is SmartScreen doing its job. Compare the SHA-256 of the ZIP
with the one on the release page before you decide. In PowerShell:

    Get-FileHash .\freeplay-*.zip

Programmet er ikke signert, så Windows vet ikke hvem som har laget det og kan vise et blått
varsel. Sammenlign SHA-256 med den på utgivelsessiden før du bestemmer deg.


WHAT IT TOUCHES / HVA DET RØRER

It asks an app to close, or moves a build folder to the Recycle Bin, only after you confirm.
It never forces anything, never asks for administrator rights and has no network code.
Its own files are in %LOCALAPPDATA%\Freeplay. To remove Freeplay, delete that folder and the exe.

Det ber en app lukke seg, eller flytter en byggemappe til papirkurven, bare når du bekrefter.
Det tvinger aldri noe, ber aldri om administrator og har ingen nettverkskode.
Egne filer ligger i %LOCALAPPDATA%\Freeplay. Slett mappen og exe-filen for å fjerne alt.

# Kjører cargo med den portable verktøykjeden. Endrer miljøet bare for denne prosessen.
# Bruk:  .\bygg.ps1            bygger dist\spillrom.exe
#        .\bygg.ps1 test       kjører testene (alle cargo-argumenter virker)
$rot = $PSScriptRoot
$env:CARGO_HOME = "$rot\.toolchain\cargo-home"
$env:PATH = "$rot\.toolchain\rust\bin;$rot\.toolchain\llvm-mingw\bin;$env:PATH"
Set-Location $rot
if ($args.Count -gt 0) { & cargo @args; exit $LASTEXITCODE }
& cargo build --release --locked
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
New-Item -ItemType Directory -Force "$rot\dist" | Out-Null
Copy-Item "$rot\target\release\spillrom.exe" "$rot\dist\spillrom.exe" -Force
Write-Output "Ferdig: $rot\dist\spillrom.exe"

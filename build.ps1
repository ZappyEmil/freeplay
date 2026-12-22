# Runs cargo. Uses the portable toolchain from tools\setup.ps1 if it is there, otherwise the one on PATH.
#   .\build.ps1                builds target\release\spillrom.exe
#   .\build.ps1 test           any cargo command works
$root = $PSScriptRoot
if (Test-Path "$root\.toolchain\rust\bin\cargo.exe") {
    $env:CARGO_HOME = "$root\.toolchain\cargo-home"
    $env:PATH = "$root\.toolchain\rust\bin;$root\.toolchain\llvm-mingw\bin;$env:PATH"
}
$what = if ($args.Count) { $args } else { @('build', '--release', '--locked') }
Push-Location $root
try { & cargo @what } finally { Pop-Location }
exit $LASTEXITCODE

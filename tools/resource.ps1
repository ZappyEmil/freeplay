# Compiles icon, manifest and version details into assets\spillrom.res, which both the GNU and the
# MSVC linker accept. Only needed after changing one of them. Uses the toolchain from tools\setup.ps1.
$root = Split-Path $PSScriptRoot
& "$root\.toolchain\llvm-mingw\bin\llvm-rc.exe" /FO "$root\assets\spillrom.res" "$root\assets\spillrom.rc"
exit $LASTEXITCODE

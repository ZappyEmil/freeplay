# Compiles icon, manifest and version details into assets\freeplay.res, which both the GNU and the
# MSVC linker accept. Only needed after changing one of them. Uses the toolchain from tools\setup.ps1.
$root = Split-Path $PSScriptRoot
& "$root\.toolchain\llvm-mingw\bin\llvm-rc.exe" /FO "$root\assets\freeplay.res" "$root\assets\freeplay.rc"
exit $LASTEXITCODE

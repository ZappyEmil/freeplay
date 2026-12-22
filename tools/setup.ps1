# Fetches Rust and a linker into .toolchain, and nowhere else. No administrator, no PATH, no registry.
# About 300 MB to download and 1.8 GB on disk. Delete .toolchain to remove it.
# Not needed if you already have Rust from rustup.rs with the Visual Studio build tools.
param([string]$Dir = (Join-Path (Split-Path $PSScriptRoot) '.toolchain'))
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
if (Test-Path "$Dir\rust\bin\cargo.exe") { Write-Output "Already there: $Dir"; exit 0 }
$rust = 'https://static.rust-lang.org/dist/2026-11-27'
$files = [ordered]@{
    "$rust/rustc-1.100.1-x86_64-pc-windows-gnullvm.tar.xz"    = 'e50918a280ca25e47a72db6c696b9f84af2c70343b764d59deca9d5847d051ac'
    "$rust/rust-std-1.100.1-x86_64-pc-windows-gnullvm.tar.xz" = '3bb7db0c0ccd10dd6f4c4f15929d0a0f7552e6972a3957121c3252d69369d3d7'
    "$rust/cargo-1.100.1-x86_64-pc-windows-gnullvm.tar.xz"    = '69416f0b99f31caab3b0456a220bb53b1375aef2cfb98f4f21c8bda5260e70cf'
    "$rust/clippy-1.100.1-x86_64-pc-windows-gnullvm.tar.xz"   = 'f1ea3cedaba3db53d08e0d4f876ffd28f9559d6b63a1d1937615576b65de3cbb'
    'https://github.com/mstorsjo/llvm-mingw/releases/download/20261215/llvm-mingw-20261215-ucrt-x86_64.zip' = '3a8a99a53ba23f48e8f9c41214e3170a97aeb1b0b7d9dd2eb4e2c514669a2797'
}
$tmp = "$Dir\download"
New-Item -ItemType Directory -Force $tmp, "$Dir\rust" | Out-Null
foreach ($url in $files.Keys) {
    $f = Join-Path $tmp ($url -split '/')[-1]
    Write-Output "Fetching $(Split-Path $f -Leaf)"
    Invoke-WebRequest -UseBasicParsing $url -OutFile $f
    if ((Get-FileHash $f -Algorithm SHA256).Hash -ne $files[$url]) { throw "$f does not match its SHA-256. Nothing was installed." }
}
$tar = "$env:SystemRoot\System32\tar.exe"
foreach ($f in Get-ChildItem $tmp -Filter *.tar.xz) {
    $x = "$tmp\x"
    New-Item -ItemType Directory -Force $x | Out-Null
    & $tar -xf $f.FullName -C $x --strip-components=1
    if ($LASTEXITCODE) { throw "Could not unpack $f" }
    # Each archive holds one or more components with their own manifest.in.
    Get-ChildItem $x -Directory | Where-Object { Test-Path "$($_.FullName)\manifest.in" } | ForEach-Object {
        Remove-Item "$($_.FullName)\manifest.in"
        Copy-Item "$($_.FullName)\*" "$Dir\rust" -Recurse -Force
    }
    Remove-Item $x -Recurse -Force
}
& $tar -xf (Get-ChildItem $tmp -Filter llvm-mingw*.zip).FullName -C $Dir
if ($LASTEXITCODE) { throw 'Could not unpack llvm-mingw' }
Rename-Item (Get-ChildItem $Dir -Directory -Filter llvm-mingw-*).FullName 'llvm-mingw'
Remove-Item $tmp -Recurse -Force
& "$Dir\rust\bin\rustc.exe" --version
Write-Output 'Ready. Build with .\build.ps1'

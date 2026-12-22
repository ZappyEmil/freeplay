# Builds the release and packs it: dist\freeplay-<version>-windows-x64.zip and its SHA-256.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$version = [regex]::Match((Get-Content "$root\Cargo.toml" -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
$cargoHome = if (Test-Path "$root\.toolchain\rust\bin\cargo.exe") { "$root\.toolchain\cargo-home" } elseif ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }

# Error messages in the libraries carry the path of their source. Without this, the builder's
# user name ends up in the program. Setting RUSTFLAGS replaces the ones in .cargo\config.toml.
$sep = [char]0x1f
$env:CARGO_ENCODED_RUSTFLAGS = @('-C', 'target-feature=+crt-static', "--remap-path-prefix=$cargoHome=cargo", "--remap-path-prefix=$root=freeplay") -join $sep
& "$root\build.ps1" build --release --locked
if ($LASTEXITCODE) { exit $LASTEXITCODE }
$env:CARGO_ENCODED_RUSTFLAGS = $null

$exe = "$root\target\release\freeplay.exe"
$bytes = [IO.File]::ReadAllBytes($exe)
$text = [Text.Encoding]::ASCII.GetString($bytes) + [Text.Encoding]::Unicode.GetString($bytes)
foreach ($p in @($root, $env:USERPROFILE, "\Users\$env:USERNAME", $env:COMPUTERNAME)) {
    if ($p -and $text.IndexOf($p, [StringComparison]::OrdinalIgnoreCase) -ge 0) { throw "The program contains '$p'. Not packed." }
}

$dist = "$root\dist"
$name = "freeplay-$version-windows-x64"
$stage = "$dist\$name"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item $exe, "$root\THIRD-PARTY-NOTICES.txt" $stage
# Built with the portable toolchain, the program also holds start-up code from mingw-w64.
$mingw = "$root\.toolchain\llvm-mingw\x86_64-w64-mingw32\share\mingw32\COPYING.MinGW-w64-runtime.txt"
if (Test-Path $mingw) {
    $utf8 = New-Object Text.UTF8Encoding $false
    [IO.File]::AppendAllText("$stage\THIRD-PARTY-NOTICES.txt", "`n$('-' * 60)`n`nmingw-w64 runtime`n`n" + [IO.File]::ReadAllText($mingw), $utf8)
}
Copy-Item "$root\docs\zip-readme.txt" "$stage\README.txt"
foreach ($l in 'LICENSE-MIT', 'LICENSE-APACHE') { Copy-Item "$root\$l" "$stage\$l.txt" }
$zip = "$dist\$name.zip"
if (Test-Path $zip) { Remove-Item $zip }
Compress-Archive "$stage\*" $zip -CompressionLevel Optimal
Remove-Item $stage -Recurse -Force
$hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
[IO.File]::WriteAllText("$zip.sha256", "$hash  $name.zip`n")
Write-Output ("{0}  {1:N1} MB`nSHA-256 {2}" -f $zip, ((Get-Item $zip).Length / 1MB), $hash)

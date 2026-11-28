# SPDX-License-Identifier: AGPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 Jörg Bernau <contact@onesimus.io>
<#
.SYNOPSIS
    Builds onesimus-dird-<Version>-windows-x86_64.zip with bin\ofd.exe and
    bin\oconsole.exe for the MSI of the GUI repository (package-msi.ps1 there,
    features Ofd and Oconsole).

.DESCRIPTION
    Release build for x86_64-pc-windows-msvc with OpenSSL built in (feature
    bareos-bnet/vendored-openssl, needs perl and nasm, e.g. Strawberry Perl)
    and the C runtime linked statically (crt-static), so the programs need no
    OpenSSL DLLs and no Visual C++ redistributable. Same features as the
    Debian packages (oconsole/mcp-production).

    Zip layout (package-msi.ps1 of the GUI repository looks for bin\):
        bin\ofd.exe
        bin\oconsole.exe
        VERSION        the version, first line
        LICENSE
    Next to the zip: <zip>.sha256 ("<hash>  <name>"), the value for the GUI
    repository variable DIRD_WINDOWS_ZIP_SHA256.

    Needs protoc (PROTOC or on PATH) and an MSVC developer environment.

.EXAMPLE
    .\scripts\windows\package-zip.ps1 -Version 0.2.0 -OutDir dist
#>
param(
    [Parameter(Mandatory = $true)][string]$Version,
    [string]$OutDir = 'dist'
)
$ErrorActionPreference = 'Stop'
$Repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
Set-Location $Repo

$Target = 'x86_64-pc-windows-msvc'
$env:RUSTFLAGS = (($env:RUSTFLAGS, '-C target-feature=+crt-static') -join ' ').Trim()
# vendored OpenSSL: an OPENSSL_DIR of the environment must not win
Remove-Item Env:OPENSSL_DIR, Env:OPENSSL_NO_VENDOR -ErrorAction SilentlyContinue

# cargo reports progress on stderr; Windows PowerShell 5.1 turns that into
# errors under "Stop" once the output is redirected, so its exit code decides
$ErrorActionPreference = 'Continue'
cargo build --release --locked --target $Target -p ofd -p oconsole `
    --no-default-features --features 'oconsole/mcp-production,bareos-bnet/vendored-openssl' 2>&1 |
    ForEach-Object { if ($_ -is [System.Management.Automation.ErrorRecord]) { $_.Exception.Message } else { $_ } }
$cargoExit = $LASTEXITCODE
$ErrorActionPreference = 'Stop'
if ($cargoExit -ne 0) { throw "cargo build failed ($cargoExit)" }

$TargetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Repo 'target' }
$Bin = Join-Path $TargetDir "$Target\release"
$Name = "onesimus-dird-$Version-windows-x86_64"
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$OutDir = (Resolve-Path $OutDir).Path
$Stage = Join-Path $OutDir $Name
if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
New-Item -ItemType Directory -Force -Path (Join-Path $Stage 'bin') | Out-Null
foreach ($exe in 'ofd.exe', 'oconsole.exe') {
    Copy-Item (Join-Path $Bin $exe) (Join-Path $Stage "bin\$exe")
}
Set-Content -Path (Join-Path $Stage 'VERSION') -Value $Version -Encoding ascii
Copy-Item (Join-Path $Repo 'LICENSE') (Join-Path $Stage 'LICENSE')

# OpenSSL and the C runtime are linked in: no OpenSSL, VC++ or UCRT DLLs
$dumpbin = Get-Command dumpbin -ErrorAction SilentlyContinue
if ($dumpbin) {
    foreach ($exe in 'ofd.exe', 'oconsole.exe') {
        $deps = & $dumpbin.Source /nologo /dependents (Join-Path $Stage "bin\$exe") |
            ForEach-Object { $_.Trim() } | Where-Object { $_ -match '\.dll$' }
        $foreign = $deps | Where-Object { $_ -match '^(libssl|libcrypto|vcruntime|msvcp|ucrtbase|api-ms-win-crt)' }
        Write-Host "$exe needs: $($deps -join ', ')"
        if ($foreign) { throw "$exe is not linked statically, it needs: $($foreign -join ', ')" }
    }
}

$Zip = Join-Path $OutDir "$Name.zip"
if (Test-Path $Zip) { Remove-Item -Force $Zip }
# the zip holds bin\, VERSION and LICENSE at its top
Compress-Archive -Path (Join-Path $Stage '*') -DestinationPath $Zip
Remove-Item -Recurse -Force $Stage
$Hash = (Get-FileHash -Algorithm SHA256 $Zip).Hash.ToLower()
Set-Content -Path "$Zip.sha256" -Value "$Hash  $Name.zip" -Encoding ascii
Write-Host "$Zip"
Write-Host "SHA-256 $Hash"

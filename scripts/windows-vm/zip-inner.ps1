# SPDX-License-Identifier: AGPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 Jörg Bernau <contact@onesimus.io>
# Test of scripts/windows/package-zip.ps1 (Windows zip of the release workflow) on the Windows host,
# started detached by zip.sh; own target dir D:\odir-test\target-zip, result in D:\odir-test\zip
$ErrorActionPreference = 'Continue'
Set-Location D:\odir-test\src
$env:PROTOC = 'D:\onesimus-ci\protoc\bin\protoc.exe'
$env:CARGO_TARGET_DIR = 'D:\odir-test\target-zip'
$env:PATH = "$env:USERPROFILE\.cargo\bin;" + $env:PATH
& "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\Launch-VsDevShell.ps1" -VsInstallationPath "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools" -Arch amd64 -SkipAutomaticLocation | Out-Null
Remove-Item D:\odir-test\zip.done -ErrorAction SilentlyContinue
$version = (Get-Content D:\odir-test\zip-version.txt -TotalCount 1).Trim()
& D:\odir-test\src\scripts\windows\package-zip.ps1 -Version $version -OutDir D:\odir-test\zip *>&1 | Tee-Object -FilePath D:\odir-test\zip.log
"exit=$?" | Out-File D:\odir-test\zip.done

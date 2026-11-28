# SPDX-License-Identifier: AGPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 Jörg Bernau <contact@onesimus.io>
Get-Process ofd -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq 'D:\odir-test\bin\ofd.exe' } | Stop-Process -Force
Start-Sleep 1
$buildProfile = if (Test-Path D:\odir-test\release.flag) { 'release' } else { 'debug' }
Copy-Item D:\odir-test\target\$buildProfile\ofd.exe D:\odir-test\bin\ofd.exe -Force
"ofd.exe: $buildProfile"
(Get-Item D:\odir-test\bin\ofd.exe).LastWriteTime

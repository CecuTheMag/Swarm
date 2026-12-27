# swarm-agent's Windows packages, into dist\: a per-user .msi (no administrator rights)
# and a zip (spec 0022, step 5), and the .msi for a computer many people share (spec
# 0051). Needs the .NET SDK for WiX.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"' | Select-Object -First 1).Matches.Groups[1].Value
cargo build --release --locked -p agent -p tray -p lab-setup
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
# WiX 5: the last version without the maintenance-fee licence of WiX 6 and later.
dotnet tool install --global wix --version 5.0.2
if ($LASTEXITCODE -ne 0) { throw 'installing wix failed' }
New-Item -ItemType Directory -Force dist | Out-Null
wix build packaging\windows\swarm-agent.wxs -arch x64 -d "Version=$version" `
  -d "Bin=target\release\swarm-agent.exe" -d "Tray=target\release\swarm-tray.exe" -o "dist\swarm-agent-$version-windows-x86_64.msi"
if ($LASTEXITCODE -ne 0) { throw 'wix build failed' }
wix build packaging\windows\swarm-lab.wxs -arch x64 -d "Version=$version" `
  -d "Bin=target\release\swarm-agent.exe" -d "Tray=target\release\swarm-tray.exe" `
  -d "LabSetup=target\release\lab-setup.exe" -o "dist\swarm-lab-$version-windows-x86_64.msi"
if ($LASTEXITCODE -ne 0) { throw 'wix build of the lab installer failed' }
Remove-Item -ErrorAction SilentlyContinue dist\*.wixpdb
$name = "swarm-agent-$version-windows-x86_64"
New-Item -ItemType Directory -Force "dist\$name" | Out-Null
Copy-Item target\release\swarm-agent.exe, target\release\swarm-tray.exe "dist\$name\"
Copy-Item docs\agent.md "dist\$name\README.md"
Copy-Item LICENSE "dist\$name\LICENSE.txt"
Compress-Archive -Force -Path "dist\$name" -DestinationPath "dist\$name.zip"
Remove-Item -Recurse "dist\$name"
Get-ChildItem dist

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

Write-Host "=== 1. Build Release (target_dist) ==="
cargo build --workspace --release --target-dir target_dist

New-Item -ItemType Directory -Force -Path "dist" | Out-Null
New-Item -ItemType Directory -Force -Path "installer\deps" | Out-Null

if (-not (Test-Path "installer\deps\PawnIO_setup.exe")) {
    Invoke-WebRequest -Uri "https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe" -OutFile "installer\deps\PawnIO_setup.exe" -UseBasicParsing
}

if (-not (Test-Path "installer\deps\LpcACPIEC.bin")) {
    Invoke-WebRequest -Uri "https://github.com/namazso/PawnIO.Modules/releases/download/0.2.12/release_0_2_12.zip" -OutFile "installer\deps\modules.zip" -UseBasicParsing
    Expand-Archive -Path "installer\deps\modules.zip" -DestinationPath "installer\deps\modules_extracted" -Force
    $bin = Get-ChildItem "installer\deps\modules_extracted" -Recurse -Filter "LpcACPIEC.bin" | Select-Object -First 1
    Copy-Item $bin.FullName "installer\deps\LpcACPIEC.bin" -Force
    Remove-Item "installer\deps\modules.zip","installer\deps\modules_extracted" -Recurse -Force
}

Write-Host "=== 2. Portable ZIP ==="
$portDir = "dist\portable_tmp"
Remove-Item $portDir -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path "$portDir\assets" | Out-Null
Copy-Item "target_dist\release\msi-control-gui.exe" "$portDir\"
Copy-Item "target_dist\release\msi-control-cli.exe" "$portDir\"
Copy-Item "installer\deps\LpcACPIEC.bin" "$portDir\assets\"
Copy-Item "installer\deps\PawnIO_setup.exe" "$portDir\"
Compress-Archive -Path "$portDir\*" -DestinationPath "dist\MSI-Control-Center-Portable-v0.1.1.zip" -Force
Remove-Item $portDir -Recurse -Force

Write-Host "=== 3. Inno Setup Compiler ==="
$iscc = @(
    "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
    "C:\Program Files\Inno Setup 6\ISCC.exe",
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1

if (-not $iscc) {
    Write-Error "ISCC.exe (Inno Setup 6) non trovato!"
    exit 1
}

& $iscc "installer\MSIControlCenter.iss"
Get-ChildItem "dist" | Select-Object Name, @{N='SizeMB';E={[math]::Round($_.Length/1MB,2)}} | Format-Table -AutoSize

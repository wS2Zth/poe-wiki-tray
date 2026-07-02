$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

if ($env:OS -ne "Windows_NT") {
    throw "Bu script yalnızca Windows üzerinde çalıştırılabilir."
}

$ProjectRoot = Split-Path -Parent $PSScriptRoot
Set-Location $ProjectRoot

function Invoke-Checked {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Description,
        [Parameter(Mandatory = $true)]
        [scriptblock]$Command
    )

    & $Command
    if ($LASTEXITCODE -ne 0) {
        throw "$Description başarısız oldu (exit code: $LASTEXITCODE)."
    }
}

foreach ($Command in @("node", "npm", "rustc", "cargo")) {
    if (-not (Get-Command $Command -ErrorAction SilentlyContinue)) {
        throw "Gerekli komut bulunamadı: $Command. README.md içindeki Windows gereksinimlerini kurun."
    }
}

Write-Host "Frontend bağımlılıkları kuruluyor..."
Invoke-Checked "npm ci" { npm ci }

Write-Host "Frontend doğrulanıyor..."
Invoke-Checked "TypeScript kontrolü" { npm run typecheck }

Write-Host "Rust format, lint ve test kontrolleri çalıştırılıyor..."
Push-Location "$ProjectRoot\src-tauri"
try {
    Invoke-Checked "cargo fmt" { cargo fmt --all -- --check }
    Invoke-Checked "cargo clippy" { cargo clippy --all-targets --all-features -- -D warnings }
    Invoke-Checked "cargo test" { cargo test }
}
finally {
    Pop-Location
}

Write-Host "Windows MSI ve NSIS installer paketleri oluşturuluyor..."
Invoke-Checked "Tauri Windows build" { npm run tauri -- build --bundles msi,nsis }

$MsiPath = "$ProjectRoot\src-tauri\target\release\bundle\msi"
$NsisPath = "$ProjectRoot\src-tauri\target\release\bundle\nsis"

Write-Host "Build tamamlandı."
Get-ChildItem -Path $MsiPath, $NsisPath -File | Select-Object FullName, Length

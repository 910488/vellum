[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"
$utf8 = New-Object System.Text.UTF8Encoding($false)
[Console]::OutputEncoding = $utf8
$OutputEncoding = $utf8

$repo = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$packageJson = [IO.File]::ReadAllText((Join-Path $repo "package.json"), [Text.Encoding]::UTF8)
$version = ($packageJson | ConvertFrom-Json).version

function Invoke-Checked([string] $Name, [scriptblock] $Work) {
    Write-Host "==> $Name"
    & $Work
    if ($LASTEXITCODE -ne 0) {
        throw "$Name failed with exit code $LASTEXITCODE"
    }
}

function Sha256([string] $Path) {
    (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

if (-not (Get-Command pnpm -ErrorAction SilentlyContinue)) {
    throw "pnpm is required"
}

Invoke-Checked "Install JavaScript dependencies" { pnpm --dir $repo install --frozen-lockfile }
Invoke-Checked "Build Vellum $version NSIS" {
    pnpm --dir $repo exec tauri build --bundles nsis
}

$installerPath = Join-Path $repo "target\release\bundle\nsis\Vellum_${version}_x64-setup.exe"
if (-not (Test-Path -LiteralPath $installerPath -PathType Leaf)) {
    throw "NSIS installer was not produced"
}
Write-Host ""
Write-Host "Local release ready: $installerPath"
Write-Host "SHA-256: $(Sha256 $installerPath)"

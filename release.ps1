[CmdletBinding()]
param(
    [Parameter(Mandatory = $true, Position = 0)]
    [ValidateNotNullOrEmpty()]
    [string] $ReleaseNote,

    [Parameter()]
    [string] $Tag
)

$ErrorActionPreference = 'Stop'

if (-not (Get-Command gh -ErrorAction SilentlyContinue)) {
    throw 'GitHub CLI (gh) ist nicht installiert oder nicht im PATH.'
}

$repoRoot = $PSScriptRoot
$manifestPath = Join-Path $repoRoot 'Cargo.toml'
$exePath = Join-Path $repoRoot 'target\release\sleep-in-x.exe'

if (-not (Test-Path $manifestPath)) {
    throw "Cargo.toml wurde nicht gefunden: $manifestPath"
}

if (-not $Tag) {
    $versionLine = Select-String -Path $manifestPath -Pattern '^\s*version\s*=\s*"([^"]+)"' |
        Select-Object -First 1
    if (-not $versionLine -or $versionLine.Line -notmatch '^\s*version\s*=\s*"([^"]+)"') {
        throw 'Die Version konnte nicht aus Cargo.toml gelesen werden.'
    }
    $Tag = "v$($Matches[1])"
}

gh auth status
if ($LASTEXITCODE -ne 0) {
    throw 'Nicht bei GitHub angemeldet. Bitte zuerst `gh auth login` ausführen.'
}

Push-Location $repoRoot
try {
    $stdoutFile = [System.IO.Path]::GetTempFileName()
    $stderrFile = [System.IO.Path]::GetTempFileName()
    try {
        $cargo = (Get-Command cargo.exe -ErrorAction Stop).Source
        $build = Start-Process -FilePath $cargo -ArgumentList 'build --release' `
            -WorkingDirectory $repoRoot -NoNewWindow -Wait -PassThru `
            -RedirectStandardOutput $stdoutFile -RedirectStandardError $stderrFile
        Get-Content -LiteralPath $stdoutFile | ForEach-Object { Write-Host $_ }
        Get-Content -LiteralPath $stderrFile | ForEach-Object { Write-Host $_ }
    }
    finally {
        Remove-Item -LiteralPath $stdoutFile, $stderrFile -Force -ErrorAction SilentlyContinue
    }
    if ($build.ExitCode -ne 0) {
        throw 'Der Release-Build ist fehlgeschlagen.'
    }

    if (-not (Test-Path $exePath)) {
        throw "Die EXE wurde nach dem Build nicht gefunden: $exePath"
    }

    gh release create $Tag $exePath --title $Tag --notes $ReleaseNote
    if ($LASTEXITCODE -ne 0) {
        throw "GitHub Release '$Tag' konnte nicht erstellt werden."
    }
}
finally {
    Pop-Location
}

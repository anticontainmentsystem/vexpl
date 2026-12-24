param(
    [switch]$WithWidget,
    [string]$Tag = ""
)

$ErrorActionPreference = "Stop"
$Repo = "anticontainmentsystem/vexpl"

if (-not $Tag) {
    try {
        $rel = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{ "User-Agent" = "VEXPL-Installer" }
        $Tag = $rel.tag_name
    } catch {
        $rels = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases?per_page=1" -Headers @{ "User-Agent" = "VEXPL-Installer" }
        $Tag = $rels[0].tag_name
    }
}

$Ver = $Tag.TrimStart("v")
$ExeName = if ($WithWidget) {
    "VEXPL-WithWidget-$Ver-Windows-x64-Setup.exe"
} else {
    "VEXPL-$Ver-Windows-x64-Setup.exe"
}

$BaseUrl = "https://github.com/$Repo/releases/download/$Tag"
$TmpDir = Join-Path $env:TEMP ("vexpl_install_" + [Guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null
$ExePath = Join-Path $TmpDir $ExeName
$SumsPath = Join-Path $TmpDir "SHA256SUMS.txt"

try {
    Write-Host "==> Downloading $ExeName ($Tag)..." -ForegroundColor Cyan
    Invoke-WebRequest -Uri "$BaseUrl/$ExeName" -OutFile $ExePath
    try {
        Invoke-WebRequest -Uri "$BaseUrl/SHA256SUMS.txt" -OutFile $SumsPath
        $line = Get-Content $SumsPath | Where-Object { $_ -match ("\s+" + [regex]::Escape($ExeName) + "$") } | Select-Object -First 1
        if ($line) {
            $expected = ($line -split '\s+')[0].ToLower()
            $actual = (Get-FileHash -Path $ExePath -Algorithm SHA256).Hash.ToLower()
            if ($expected -ne $actual) {
                throw "SHA-256 mismatch for $ExeName (expected $expected, got $actual)"
            }
            Write-Host "==> Verified SHA-256 checksum." -ForegroundColor Green
        }
    } catch {
        Write-Warning "Could not verify SHA256SUMS.txt: $_"
    }

    Write-Host "==> Launching installer..." -ForegroundColor Cyan
    Start-Process -FilePath $ExePath -Wait
} finally {
    Remove-Item -Path $TmpDir -Recurse -Force -ErrorAction SilentlyContinue
}

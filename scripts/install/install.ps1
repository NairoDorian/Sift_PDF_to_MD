<#
.SYNOPSIS
  Per-user one-line installer for Sift on Windows (no administrator rights required).

.DESCRIPTION
  Downloads the newest official Sift portable release zip from GitHub Releases, verifies its
  SHA-256 checksum strictly against sift-release.json, extracts to a temporary folder, and runs
  the release's own `sift.exe install` so Start Menu, Installed Apps, and in-app self-updates
  all share one identical installation layout in %LOCALAPPDATA%\Sift.

.EXAMPLE
  irm https://raw.githubusercontent.com/NairoDorian/Sift_PDF_to_MD/main/scripts/install/install.ps1 | iex

.EXAMPLE
  $env:SIFT_LANE = 'dev'; irm https://raw.githubusercontent.com/NairoDorian/Sift_PDF_to_MD/main/scripts/install/install.ps1 | iex
#>
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'

    $Repo = 'NairoDorian/Sift_PDF_to_MD'
    $rawLane = if ($env:SIFT_LANE) { $env:SIFT_LANE } elseif ($env:SIFT_CHANNEL) { $env:SIFT_CHANNEL } else { 'release' }
    $Lane = switch ($rawLane.Trim().ToLowerInvariant()) {
        'release' { 'release' }
        'stable'  { 'release' }
        default   { 'dev' }
    }
    $Version = if ($env:SIFT_VERSION) { $env:SIFT_VERSION.Trim() } else { '' }
    $NoOpen = $env:SIFT_NO_OPEN -in @('1', 'true', 'yes')
    $Headers = @{ 'User-Agent' = 'sift-install-script'; 'Accept' = 'application/vnd.github+json' }
    if ($env:GITHUB_TOKEN) { $Headers['Authorization'] = "Bearer $($env:GITHUB_TOKEN)" }

    Write-Host ''
    Write-Host 'Sift installer (Windows x64, per-user — no administrator needed)' -ForegroundColor Yellow

    if ($env:SIFT_UPDATE_URL) {
        $manifestUrl = $env:SIFT_UPDATE_URL.TrimEnd('/')
        if (-not $manifestUrl.EndsWith('.json')) { $manifestUrl = "$manifestUrl/sift-release.json" }
        Write-Host "  Fetching release manifest from $manifestUrl ..."
        $manifest = Invoke-RestMethod -Uri $manifestUrl -Headers $Headers
    } elseif ($Version) {
        $tag = if ($Version.StartsWith('v')) { $Version } else { "v$Version" }
        $manifestUrl = "https://github.com/$Repo/releases/download/$tag/sift-release.json"
        Write-Host "  Fetching manifest for $tag ..."
        $manifest = Invoke-RestMethod -Uri $manifestUrl -Headers $Headers
    } else {
        Write-Host "  Checking GitHub Releases ($Lane lane) ..."
        $releases = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases?per_page=20" -Headers $Headers
        $chosen = $releases | Where-Object {
            -not $_.draft -and ($Lane -ne 'release' -or (-not $_.prerelease -and -not $_.tag_name.Contains('-')))
        } | Select-Object -First 1
        if (-not $chosen) {
            throw "No published $Lane release found in $Repo."
        }
        $manifestAsset = $chosen.assets | Where-Object { $_.name -eq 'sift-release.json' } | Select-Object -First 1
        if (-not $manifestAsset) {
            throw "Release $($chosen.tag_name) does not include sift-release.json. Download the setup .exe directly from $($chosen.html_url)."
        }
        $manifest = Invoke-RestMethod -Uri $manifestAsset.browser_download_url -Headers $Headers
    }

    $asset = $manifest.assets | Where-Object { $_.target -eq 'windows-x64-portable' } | Select-Object -First 1
    if (-not $asset -or -not $asset.url -or -not $asset.sha256) {
        throw "Release $($manifest.version) does not publish a SHA-256-verified windows-x64-portable archive."
    }

    $dlUrl = $asset.url
    if (-not ($dlUrl.StartsWith('https://') -or ($env:SIFT_UPDATE_URL -and ($dlUrl.StartsWith('http://127.0.0.1:') -or $dlUrl.StartsWith('http://localhost:'))))) {
        throw "Refusing non-HTTPS download URL: $dlUrl"
    }

    $work = Join-Path ([IO.Path]::GetTempPath()) ("sift-install-" + [Guid]::NewGuid().ToString('N').Substring(0, 8))
    New-Item -ItemType Directory -Force -Path $work | Out-Null
    try {
        $zipPath = Join-Path $work $asset.file
        $mb = [Math]::Round(($asset.size / 1MB), 1)
        Write-Host "  Downloading Sift v$($manifest.version) ($($asset.file), $mb MB) ..."
        Invoke-WebRequest -Uri $dlUrl -OutFile $zipPath -Headers $Headers -UseBasicParsing

        Write-Host '  Verifying SHA-256 checksum ...'
        $actual = (Get-FileHash -Path $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
        $expected = $asset.sha256.Trim().ToLowerInvariant()
        if ($actual -ne $expected) {
            throw "SHA-256 mismatch for $($asset.file): expected $expected, got $actual"
        }

        $unpack = Join-Path $work 'unpack'
        Expand-Archive -Path $zipPath -DestinationPath $unpack -Force
        $siftExe = Join-Path $unpack 'sift.exe'
        if (-not (Test-Path $siftExe)) {
            $nested = Get-ChildItem -Path $unpack -Filter 'sift.exe' -Recurse | Select-Object -First 1
            if ($nested) { $siftExe = $nested.FullName } else { throw 'Archive did not contain sift.exe' }
        }

        $installArgs = @('install')
        if ($NoOpen) { $installArgs += '--no-open' }
        & $siftExe @installArgs
        if ($LASTEXITCODE -ne 0) {
            throw "sift install failed with exit code $LASTEXITCODE"
        }
        Write-Host "Sift v$($manifest.version) is installed." -ForegroundColor Green
    } finally {
        Remove-Item -Recurse -Force -Path $work -ErrorAction SilentlyContinue
    }
}

<#
.SYNOPSIS
  Sandboxed end-to-end test of Sift's self-updater (tamper rejection -> check -> download ->
  SHA-256 + Minisign Ed25519 verify -> out-of-tree helper swap -> outcome file -> rollback)
  against a local HTTP server.

.DESCRIPTION
  Runs completely isolated via SIFT_INSTALL_DIR, SIFT_UPDATES_DIR, SIFT_UPDATE_URL, and
  SIFT_RELEASE_PUBKEY (ephemeral Minisign test keypair).
  Touches neither %LOCALAPPDATA%\Sift nor the user's real settings or registry.
#>
param(
    [int]$Port = 18765
)
$ErrorActionPreference = 'Stop'

$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$cliExe = Join-Path $repo 'target\release\sift.exe'
$appExe = Join-Path $repo 'target\release\sift-app.exe'
$signExe = Join-Path $repo 'target\release\sift-sign.exe'
if (-not (Test-Path $cliExe)) {
    throw "Build target\release\sift.exe first (cargo build --release -p sift-cli)."
}
if (-not (Test-Path $signExe)) {
    throw "Build target\release\sift-sign.exe first (cargo build --release -p sift-sign)."
}

$work = Join-Path ([IO.Path]::GetTempPath()) ("sift-update-sandbox-" + [Guid]::NewGuid().ToString('N').Substring(0, 8))
$install = Join-Path $work 'install'
$updates = Join-Path $work 'updates'
$serve = Join-Path $work 'serve'
$payload = Join-Path $work 'payload'

New-Item -ItemType Directory -Force -Path $install, $updates, $serve, $payload | Out-Null

function New-MockInstall([string]$dir, [string]$ver, [string]$marker) {
    New-Item -ItemType Directory -Force -Path (Join-Path $dir 'prompts\surya-2.5'), (Join-Path $dir 'catalog') | Out-Null
    Copy-Item $cliExe (Join-Path $dir 'sift.exe')
    if (Test-Path $appExe) {
        Copy-Item $appExe (Join-Path $dir 'sift-app.exe')
    } else {
        Copy-Item $cliExe (Join-Path $dir 'sift-app.exe')
    }
    Set-Content -Path (Join-Path $dir 'pdfium.dll') -Value 'mock-pdfium' -NoNewline
    Set-Content -Path (Join-Path $dir 'catalog\surya-2.5.toml') -Value 'id = "surya-2.5"'
    Set-Content -Path (Join-Path $dir 'BUILD-MARKER.txt') -Value $marker -NoNewline
    $toml = @"
version = "$ver"
lane = "dev"
commit = "1111111"
time = 1700000000
origin = "sandbox"
"@
    [IO.File]::WriteAllText((Join-Path $dir 'install.toml'), $toml, [Text.UTF8Encoding]::new($false))
}

$serverProc = $null
$checks = New-Object System.Collections.Generic.List[object]
function Add-Check([string]$name, [bool]$pass) {
    $checks.Add([pscustomobject]@{ Check = $name; Pass = $pass })
}

try {
    # 1. Seed sandbox install at 1.0.0-beta.2 with preserved NSIS uninstall.exe + portable Data/.
    New-MockInstall $install '1.0.0-beta.2' 'OLD-BUILD'
    Set-Content -Path (Join-Path $install 'uninstall.exe') -Value 'keep-me' -NoNewline
    New-Item -ItemType Directory -Force -Path (Join-Path $install 'Data') | Out-Null
    Set-Content -Path (Join-Path $install 'Data\settings.toml') -Value 'preserved = true'

    # 2. Generate ephemeral Minisign test keypair & build a signed 9.9.9-dev.1 zip on localhost.
    $testKey = Join-Path $work 'test.key'
    $testPub = Join-Path $work 'test.pub'
    & $signExe keygen $testKey $testPub | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "sift-sign keygen failed" }

    New-MockInstall $payload '9.9.9-dev.1' 'NEW-BUILD'
    $zipName = 'Sift_9.9.9-dev.1_win-x64.zip'
    $zipPath = Join-Path $serve $zipName
    Compress-Archive -Path (Join-Path $payload '*') -DestinationPath $zipPath -Force
    $sha = (Get-FileHash -Path $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $size = (Get-Item $zipPath).Length

    & $signExe sign $zipPath dev 9.9.9-dev.1 abcdef1234567890abcdef1234567890abcdef12 --key-file $testKey | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "sift-sign sign failed" }
    $goodSig = (Get-Content -Raw "$zipPath.minisig").Trim()

    # Build a tampered copy (SHA-256 matches the tampered bytes, but Minisign signature is for the untampered zip!)
    $tamperedZipName = 'Sift_9.9.9-dev.1_tampered_win-x64.zip'
    $tamperedZipPath = Join-Path $serve $tamperedZipName
    Copy-Item $zipPath $tamperedZipPath
    Add-Content -Path $tamperedZipPath -Value 'TAMPERED' -NoNewline
    $tamperedSha = (Get-FileHash -Path $tamperedZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    $tamperedSize = (Get-Item $tamperedZipPath).Length

    function Write-Manifest([string]$file, [string]$hash, [long]$len, [string]$sig) {
        $manifest = @{
            version = '9.9.9-dev.1'
            tag = 'v9.9.9-dev.1'
            lane = 'dev'
            commit = 'abcdef1234567890abcdef1234567890abcdef12'
            published = '2026-12-01'
            notes = 'Sandbox update test release'
            url = "http://127.0.0.1:$Port/"
            assets = @(
                @{
                    target = 'windows-x64-portable'
                    file = $file
                    url = "http://127.0.0.1:$Port/$file"
                    size = $len
                    sha256 = $hash
                    signature = $sig
                }
            )
        } | ConvertTo-Json -Depth 5
        [IO.File]::WriteAllText((Join-Path $serve 'sift-release.json'), $manifest, [Text.UTF8Encoding]::new($false))
    }

    # Start a tiny localhost HTTP server using Python stdlib (via uv or python).
    $py = if (Get-Command python -ErrorAction SilentlyContinue) { 'python' } else { 'uv' }
    if ($py -eq 'python') {
        $serverProc = Start-Process -FilePath python -ArgumentList @('-m', 'http.server', "$Port", '--bind', '127.0.0.1', '--directory', $serve) -WindowStyle Hidden -PassThru
    } else {
        $serverProc = Start-Process -FilePath uv -ArgumentList @('run', '--no-project', 'python', '-m', 'http.server', "$Port", '--bind', '127.0.0.1', '--directory', $serve) -WindowStyle Hidden -PassThru
    }
    Start-Sleep -Milliseconds 800

    $env:SIFT_INSTALL_DIR = $install
    $env:SIFT_UPDATES_DIR = $updates
    $env:SIFT_UPDATE_URL = "http://127.0.0.1:$Port"
    $env:SIFT_RELEASE_PUBKEY = (Get-Content -Raw $testPub)

    $sandboxCli = Join-Path $install 'sift.exe'

    # 2b. Negative check: tampered archive with matching SHA-256 but invalid Minisign signature MUST be refused!
    Write-Manifest $tamperedZipName $tamperedSha $tamperedSize $goodSig
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    & $sandboxCli update download --lane dev 2>&1 | ForEach-Object { Write-Host $_ }
    $tamperRc = $LASTEXITCODE
    $ErrorActionPreference = $prevEap
    Add-Check 'tampered archive rejected by Minisign verification' (
        $tamperRc -ne 0 -and -not (Test-Path (Join-Path $updates 'staged\9.9.9-dev.1')))

    # Switch manifest to the authentic signed zip for the full happy-path test.
    Write-Manifest $zipName $sha $size $goodSig

    # 3. Check reports update available (exit code 10).
    & $sandboxCli update check --lane dev | Out-Host
    Add-Check 'update check returns exit code 10 (update available)' ($LASTEXITCODE -eq 10)

    # 4. Download & verify SHA-256 + Minisign into updates/staged.
    & $sandboxCli update download --lane dev | Out-Host
    Add-Check 'update download succeeds and stages 9.9.9-dev.1' ($LASTEXITCODE -eq 0 -and (Test-Path (Join-Path $updates 'staged\9.9.9-dev.1\install.toml')))

    # 5. Install via out-of-tree helper (--no-reopen).
    & $sandboxCli update install --lane dev --no-reopen | Out-Host
    Add-Check 'update install launches helper cleanly' ($LASTEXITCODE -eq 0)

    # Wait for helper to finish swap.
    $deadline = (Get-Date).AddSeconds(20)
    while ((Get-Date) -lt $deadline) {
        if ((Get-Content (Join-Path $install 'BUILD-MARKER.txt') -Raw -ErrorAction SilentlyContinue) -eq 'NEW-BUILD') {
            break
        }
        Start-Sleep -Milliseconds 200
    }
    Start-Sleep -Milliseconds 300

    Add-Check 'install swapped to NEW-BUILD (9.9.9-dev.1)' ((Get-Content (Join-Path $install 'BUILD-MARKER.txt') -Raw) -eq 'NEW-BUILD')
    Add-Check 'previous version kept in .previous (OLD-BUILD)' ((Get-Content (Join-Path $install '.previous\BUILD-MARKER.txt') -Raw) -eq 'OLD-BUILD')
    Add-Check 'uninstall.exe and Data\settings.toml preserved across swap' (
        (Get-Content (Join-Path $install 'uninstall.exe') -Raw) -eq 'keep-me' -and
        (Test-Path (Join-Path $install 'Data\settings.toml')))
    Add-Check 'last-update.toml outcome written cleanly' (
        (Test-Path (Join-Path $updates 'last-update.toml')) -and
        ((Get-Content (Join-Path $updates 'last-update.toml') -Raw) -match 'action = "updated"'))

    # 6. Roll back via out-of-tree helper (--no-reopen).
    & $sandboxCli update rollback --no-reopen | Out-Host
    $deadline = (Get-Date).AddSeconds(20)
    while ((Get-Date) -lt $deadline) {
        if ((Get-Content (Join-Path $install 'BUILD-MARKER.txt') -Raw -ErrorAction SilentlyContinue) -eq 'OLD-BUILD') {
            break
        }
        Start-Sleep -Milliseconds 200
    }
    Start-Sleep -Milliseconds 300

    Add-Check 'rollback restored OLD-BUILD (1.0.0-beta.2)' ((Get-Content (Join-Path $install 'BUILD-MARKER.txt') -Raw) -eq 'OLD-BUILD')
    Add-Check 'uninstall.exe and Data\settings.toml preserved across rollback' (
        (Get-Content (Join-Path $install 'uninstall.exe') -Raw) -eq 'keep-me' -and
        (Test-Path (Join-Path $install 'Data\settings.toml')))
    Add-Check 'last-update.toml records rolled_back' (
        (Test-Path (Join-Path $updates 'last-update.toml')) -and
        ((Get-Content (Join-Path $updates 'last-update.toml') -Raw) -match 'action = "rolled_back"'))
} finally {
    if ($serverProc -and -not $serverProc.HasExited) {
        Stop-Process -Id $serverProc.Id -Force -ErrorAction SilentlyContinue
    }
    Remove-Item env:SIFT_INSTALL_DIR, env:SIFT_UPDATES_DIR, env:SIFT_UPDATE_URL, env:SIFT_RELEASE_PUBKEY -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 300
    Remove-Item -Recurse -Force -Path $work -ErrorAction SilentlyContinue
}

$checks | Format-Table -AutoSize
if ($checks | Where-Object { -not $_.Pass }) { exit 1 }
exit 0

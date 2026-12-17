<#
.SYNOPSIS
    Operon CLI Installer (Windows x64)
.DESCRIPTION
    Downloads operon-windows-x64.exe, verifies SHA256, installs opn.exe into %USERPROFILE%\.operon\bin, and adds to PATH.
    to %USERPROFILE%\.operon\bin, registers gateway autostart, and starts the gateway.
#>
param(
    [switch]$NoGateway
)

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

$Repo = if ($env:OPERON_REPO) { $env:OPERON_REPO } else { "operon-system/operon" }
$AssetName = "operon-windows-x64.exe"
$BaseUrl = "https://github.com/$Repo/releases/latest/download"
$OperonHome = if ($env:OPERON_HOME) { $env:OPERON_HOME } else { Join-Path $env:USERPROFILE ".operon" }
$BinDir = Join-Path $OperonHome "bin"
$TargetExe = Join-Path $BinDir "opn.exe"
$LegacyExe = Join-Path $BinDir "operon.exe"
$TaskName = "OperonGateway"

Write-Host "[operon] Installing Operon CLI to $BinDir..." -ForegroundColor Cyan
New-Item -ItemType Directory -Path $BinDir -Force | Out-Null

$TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("operon-install-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $TmpDir -Force | Out-Null

try {
    $TmpExe = Join-Path $TmpDir $AssetName
    $SumsFile = Join-Path $TmpDir "SHA256SUMS.txt"

    Write-Host "[operon] Downloading $AssetName..." -ForegroundColor Cyan
    Invoke-WebRequest -Uri "$BaseUrl/$AssetName" -OutFile $TmpExe -UseBasicParsing

    $HasSums = $false
    try {
        Invoke-WebRequest -Uri "$BaseUrl/SHA256SUMS.txt" -OutFile $SumsFile -UseBasicParsing
        $HasSums = $true
    } catch {
        Write-Host "[operon] Warning: SHA256SUMS.txt unavailable ($($_.Exception.Message))." -ForegroundColor Yellow
    }

    if ($HasSums) {
        $ExpectedLine = Get-Content $SumsFile | Where-Object { $_ -match "\s+\*?$([regex]::Escape($AssetName))$" } | Select-Object -First 1
        if (-not $ExpectedLine) {
            throw "SHA256 entry missing for $AssetName in SHA256SUMS.txt"
        }
        $ExpectedHash = ($ExpectedLine -split '\s+')[0].ToLowerInvariant()
        $ActualHash = (Get-FileHash -Path $TmpExe -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($ActualHash -ne $ExpectedHash) {
            throw "SHA256 mismatch for $AssetName (expected $ExpectedHash, got $ActualHash)"
        }
        Write-Host "[operon] SHA256 verified." -ForegroundColor Green
    }

    # Stop active gateway and wait until binary handles close before swapping
    foreach ($Candidate in @($TargetExe, $LegacyExe)) {
        if (Test-Path $Candidate) {
            try { & $Candidate gateway stop --force 2>$null | Out-Null } catch {}
        }
    }
    for ($i = 0; $i -lt 20; $i++) {
        $Running = Get-Process -Name "operon", "opn" -ErrorAction SilentlyContinue
        if (-not $Running) { break }
        Start-Sleep -Milliseconds 250
    }

    # Avoid pwsh Move-Item -Force ERROR_ALREADY_EXISTS when replacing an existing binary across providers/volumes.
    $BackupExe = "$TargetExe.old"
    Remove-Item -Path $BackupExe -Force -ErrorAction SilentlyContinue
    if (Test-Path $TargetExe) {
        try {
            Remove-Item -Path $TargetExe -Force -ErrorAction Stop
        } catch {
            # Windows locks open executables against delete/overwrite, but allows renaming them aside.
            Move-Item -Path $TargetExe -Destination $BackupExe -Force
        }
    }
    Copy-Item -Path $TmpExe -Destination $TargetExe -Force
    Remove-Item -Path $BackupExe -Force -ErrorAction SilentlyContinue
    Remove-Item -Path $LegacyExe -Force -ErrorAction SilentlyContinue
    Write-Host "[operon] Installed binary: $TargetExe" -ForegroundColor Green
} finally {
    Remove-Item -Path $TmpDir -Recurse -Force -ErrorAction SilentlyContinue
}

# Add to User PATH idempotently
$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
$PathEntries = if ($UserPath) { $UserPath -split ';' | Where-Object { $_ -ne '' } } else { @() }
if (($PathEntries | ForEach-Object { $_.TrimEnd('\') }) -notcontains $BinDir.TrimEnd('\')) {
    $NewPath = (@($PathEntries) + $BinDir) -join ';'
    [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
    $env:Path = "$BinDir;$env:Path"
    Write-Host "[operon] Added $BinDir to User PATH." -ForegroundColor Green
} else {
    $env:Path = "$BinDir;$env:Path"
}

if (-not $NoGateway) {
    $GatewayArgs = "gateway start -H 127.0.0.1 -p 8765 -d"
    try {
        $Action = New-ScheduledTaskAction -Execute $TargetExe -Argument $GatewayArgs
        $Trigger = New-ScheduledTaskTrigger -AtLogOn
        $Settings = New-ScheduledTaskSettingsSet -StartWhenAvailable -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1) -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew
        Register-ScheduledTask -TaskName $TaskName -Action $Action -Trigger $Trigger -Settings $Settings -Description "Operon Gateway (127.0.0.1:8765)" -Force -ErrorAction Stop | Out-Null
        Write-Host "[operon] Gateway autostart Scheduled Task registered: $TaskName" -ForegroundColor Green
    } catch {
        $RunKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
        if (-not (Test-Path $RunKey)) { New-Item -Path $RunKey -Force | Out-Null }
        Set-ItemProperty -Path $RunKey -Name $TaskName -Value "`"$TargetExe`" $GatewayArgs"
        Write-Host "[operon] Gateway autostart registered via HKCU Run key: $TaskName" -ForegroundColor Green
    }

    Write-Host "[operon] Starting gateway on 127.0.0.1:8765..." -ForegroundColor Cyan
    & $TargetExe gateway start -H 127.0.0.1 -p 8765 -d

    $Healthy = $false
    for ($i = 0; $i -lt 20; $i++) {
        try {
            $Resp = Invoke-RestMethod -Uri "http://127.0.0.1:8765/api/v1/health" -TimeoutSec 2
            if ($Resp.status -eq "ok") {
                $Healthy = $true
                break
            }
        } catch {}
        Start-Sleep -Milliseconds 500
    }

    if ($Healthy) {
        Write-Host "[operon] Local API Gateway ready (127.0.0.1:8765)" -ForegroundColor Green
    } else {
        Write-Host "[operon] Warning: binary installed, but gateway health check on 127.0.0.1:8765 did not respond yet. Run 'opn gateway status' to inspect." -ForegroundColor Yellow
    }
}

$InstalledVer = (& $TargetExe --version) 2>$null
if ($InstalledVer) {
    Write-Host "[operon] Ready: $InstalledVer - Run 'opn web' (Browser UI) or 'opn desk' (Desktop App)" -ForegroundColor Cyan
}

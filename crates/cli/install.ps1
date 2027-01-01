<#
.SYNOPSIS
    Operon CLI Installer (Windows x64)
.DESCRIPTION
    Downloads operon-windows-x64.exe, verifies SHA256, installs opn.exe into %USERPROFILE%\.operon\bin,
    adds it to User PATH, registers gateway autostart, and starts the local gateway.
#>
param(
    [switch]$NoGateway
)

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
try {
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
} catch {}

$UseUnicode = [bool]($env:WT_SESSION -or $env:TERM_PROGRAM -or ($env:TERM -and $env:TERM -ne "dumb") -or $PSVersionTable.PSVersion.Major -ge 7)
$SymInfo = if ($UseUnicode) { [string][char]0x2192 } else { "->" }
$SymOk   = if ($UseUnicode) { [string][char]0x2713 } else { "[OK]" }
$SymWarn = if ($UseUnicode) { [string][char]0x26A0 } else { "[WARN]" }

function Write-Banner {
    $Title = "Operon CLI Installer (Windows x64)"
    $Sub   = "Local-first gateway & browser runtime"
    $Width = 46
    $PadTitle = $Title.PadRight($Width)
    $PadSub   = $Sub.PadRight($Width)
    if ($UseUnicode) {
        $H  = [string][char]0x2500
        $V  = [string][char]0x2502
        $TL = [string][char]0x250C
        $TR = [string][char]0x2510
        $ML = [string][char]0x251C
        $MR = [string][char]0x2524
        $BL = [string][char]0x2514
        $BR = [string][char]0x2518
        Write-Host ""
        Write-Host ($TL + ($H * ($Width + 4)) + $TR) -ForegroundColor DarkGray
        Write-Host "$V  " -NoNewline -ForegroundColor DarkGray; Write-Host $PadTitle -NoNewline -ForegroundColor Cyan; Write-Host "  $V" -ForegroundColor DarkGray
        Write-Host ($ML + ($H * ($Width + 4)) + $MR) -ForegroundColor DarkGray
        Write-Host "$V  " -NoNewline -ForegroundColor DarkGray; Write-Host $PadSub -NoNewline -ForegroundColor Gray; Write-Host "  $V" -ForegroundColor DarkGray
        Write-Host ($BL + ($H * ($Width + 4)) + $BR) -ForegroundColor DarkGray
    } else {
        Write-Host ""
        Write-Host ("+" + ("-" * ($Width + 4)) + "+") -ForegroundColor DarkGray
        Write-Host ("|  " + $PadTitle + "  |") -ForegroundColor Cyan
        Write-Host ("|  " + $PadSub + "  |") -ForegroundColor Gray
        Write-Host ("+" + ("-" * ($Width + 4)) + "+") -ForegroundColor DarkGray
    }
}

function Write-StepInfo([string]$Message) {
    Write-Host "$SymInfo " -NoNewline -ForegroundColor Cyan
    Write-Host $Message
}

function Write-StepOk([string]$Message) {
    Write-Host "$SymOk " -NoNewline -ForegroundColor Green
    Write-Host $Message
}

function Write-StepWarn([string]$Message) {
    Write-Host "$SymWarn " -NoNewline -ForegroundColor Yellow
    Write-Host $Message -ForegroundColor Yellow
}

function Invoke-OperonDownload([string]$Uri, [string]$OutFile, [switch]$ShowProgress) {
    $CurlExe = Get-Command curl.exe -ErrorAction SilentlyContinue
    if ($CurlExe) {
        $CurlArgs = if ($ShowProgress) {
            @("-fL", "--progress-bar", "--retry", "2", "--retry-delay", "1", "-o", $OutFile, $Uri)
        } else {
            @("-fsSL", "--retry", "2", "--retry-delay", "1", "-o", $OutFile, $Uri)
        }
        $PrevEap = $ErrorActionPreference
        $ErrorActionPreference = "Continue"
        try {
            & $CurlExe.Source @CurlArgs
            $ExitCode = $LASTEXITCODE
        } finally {
            $ErrorActionPreference = $PrevEap
        }
        if ($ExitCode -ne 0) {
            throw "Download failed (curl exit code $ExitCode): $Uri"
        }
        return
    }

    # PowerShell 5.1 Invoke-WebRequest is drastically slower with the default progress bar enabled.
    $PrevProgress = $ProgressPreference
    $ProgressPreference = "SilentlyContinue"
    try {
        for ($Attempt = 1; $Attempt -le 3; $Attempt++) {
            try {
                Invoke-WebRequest -Uri $Uri -OutFile $OutFile -UseBasicParsing
                return
            } catch {
                if ($Attempt -eq 3) { throw }
                Start-Sleep -Seconds 1
            }
        }
    } finally {
        $ProgressPreference = $PrevProgress
    }
}

$Repo = if ($env:OPERON_REPO) { $env:OPERON_REPO } else { "operon-system/operon" }
$AssetName = "operon-windows-x64.exe"
$BaseUrl = "https://github.com/$Repo/releases/latest/download"
$OperonHome = if ($env:OPERON_HOME) { $env:OPERON_HOME } else { Join-Path $env:USERPROFILE ".operon" }
$BinDir = Join-Path $OperonHome "bin"
$TargetExe = Join-Path $BinDir "opn.exe"
$LegacyExe = Join-Path $BinDir "operon.exe"
$TaskName = "OperonGateway"
$PathAdded = $false

Write-Banner
New-Item -ItemType Directory -Path $BinDir -Force | Out-Null

$TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("operon-install-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $TmpDir -Force | Out-Null

try {
    $TmpExe = Join-Path $TmpDir $AssetName
    $SumsFile = Join-Path $TmpDir "SHA256SUMS.txt"

    Write-StepInfo "Downloading $AssetName..."
    Invoke-OperonDownload -Uri "$BaseUrl/$AssetName" -OutFile $TmpExe -ShowProgress
    $SizeMb = [math]::Round((Get-Item $TmpExe).Length / 1MB, 1)
    Write-StepOk "Downloaded $AssetName ($SizeMb MB)"

    try {
        Invoke-OperonDownload -Uri "$BaseUrl/SHA256SUMS.txt" -OutFile $SumsFile
    } catch {
        throw "Failed to download SHA256SUMS.txt for verification ($($_.Exception.Message))."
    }

    $ExpectedLine = Get-Content $SumsFile | Where-Object { $_ -match "\s+\*?$([regex]::Escape($AssetName))$" } | Select-Object -First 1
    if (-not $ExpectedLine) {
        throw "SHA256 entry missing for $AssetName in SHA256SUMS.txt"
    }
    $ExpectedHash = ($ExpectedLine -split '\s+')[0].ToLowerInvariant()
    $ActualHash = (Get-FileHash -Path $TmpExe -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($ActualHash -ne $ExpectedHash) {
        throw "SHA256 mismatch for $AssetName (expected $ExpectedHash, got $ActualHash)"
    }
    Write-StepOk "SHA256 verified"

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
    Write-StepOk "Installed $TargetExe"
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
    $PathAdded = $true
    Write-StepOk "Added $BinDir to User PATH"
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
        Write-StepOk "Autostart registered (Scheduled Task: $TaskName)"
    } catch {
        $RunKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
        if (-not (Test-Path $RunKey)) { New-Item -Path $RunKey -Force | Out-Null }
        Set-ItemProperty -Path $RunKey -Name $TaskName -Value "`"$TargetExe`" $GatewayArgs"
        Write-StepOk "Autostart registered (HKCU Run: $TaskName)"
    }

    Write-StepInfo "Starting local gateway (127.0.0.1:8765)..."
    $PrevEap = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        $StartOutput = & $TargetExe gateway start -H 127.0.0.1 -p 8765 -d 2>&1
    } finally {
        $ErrorActionPreference = $PrevEap
    }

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
        Write-StepOk "Local gateway healthy (http://127.0.0.1:8765)"
    } else {
        Write-StepWarn "Gateway did not pass health check yet. Run 'opn gateway status' to inspect."
        if ($StartOutput) {
            foreach ($Line in $StartOutput) {
                Write-Host "  $Line" -ForegroundColor DarkGray
            }
        }
    }
}

$InstalledVer = (& $TargetExe --version) 2>$null
Write-Host ""
if ($InstalledVer) {
    Write-StepOk "Operon CLI install complete ($InstalledVer)"
} else {
    Write-StepOk "Operon CLI install complete"
}
if ($PathAdded) {
    Write-StepInfo "Open a new terminal window if another shell does not find 'opn' yet."
}
Write-Host ""
Write-Host "Next steps:" -ForegroundColor White
Write-Host "  opn setup    " -NoNewline -ForegroundColor Cyan; Write-Host "Pair phone or browser.tuquet.com (Tailscale HTTPS + QR)"
Write-Host "  opn doctor   " -NoNewline -ForegroundColor DarkGray; Write-Host "Check gateway, token, Tailscale, and browser driver" -ForegroundColor DarkGray
Write-Host "  opn desk     " -NoNewline -ForegroundColor DarkGray; Write-Host "Launch the desktop console" -ForegroundColor DarkGray
Write-Host ""

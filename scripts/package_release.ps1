<#
.SYNOPSIS
    Builds and packages a full LUTT-Coop release into dist/.
.DESCRIPTION
    1. Builds release `lutt-coop-dll` (`target/release/winhttp.dll`).
    2. Audits PE exports, ordinals, edition marker, and imports via `scripts/audit_pe.py`.
    3. Embeds the verified `winhttp.dll` (`LUTT_EMBED_DLL_PATH` + `LUTT_REQUIRE_REAL_DLL=1`)
       and builds `lutt-installer` (`target/release/LUTT-Coop-Setup.exe`).
    4. Emits into `dist/`:
       - `LUTT-Coop-v<version>.zip` (`LightUpTheTown/Binaries/Win64/winhttp.dll`,
         `tools/macos/install-mac.command`, `README.txt`, `LICENSE`)
       - `LUTT-Coop-Setup.exe`
       - `SHA256SUMS.txt` (`<sha256_lower>  <filename>` for zip, exe, winhttp.dll)
#>
[CmdletBinding()]
param(
    [string]$Version = "",
    [string]$DistDir = "",
    [string]$Python = "",
    [switch]$SkipBuild,
    [switch]$DryRun
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$DllCargoToml = Join-Path $RepoRoot "crates\lutt-coop-dll\Cargo.toml"
$TargetDll = Join-Path $RepoRoot "target\release\winhttp.dll"
$TargetInstaller = Join-Path $RepoRoot "target\release\LUTT-Coop-Setup.exe"
$AuditPeScript = Join-Path $RepoRoot "scripts\audit_pe.py"
$MacHelperSrc = Join-Path $RepoRoot "tools\macos\install-mac.command"
$LicenseSrc = Join-Path $RepoRoot "LICENSE"

function Get-CrateVersion([string]$CargoTomlPath) {
    if (Test-Path -LiteralPath $CargoTomlPath) {
        foreach ($line in Get-Content -LiteralPath $CargoTomlPath) {
            if ($line -match '^\s*version\s*=\s*"([^"]+)"') {
                return $Matches[1]
            }
        }
    }
    return "1.2.0"
}

function Resolve-PythonExe([string]$Explicit) {
    if (-not [string]::IsNullOrWhiteSpace($Explicit)) {
        return $Explicit
    }
    foreach ($cand in @("python", "python3", "py")) {
        $cmd = Get-Command $cand -ErrorAction SilentlyContinue
        if ($cmd) {
            return $cmd.Source
        }
    }
    throw "Python interpreter not found on PATH. Pass -Python <path>."
}

function Get-FileSha256Lower([string]$Path) {
    (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Assert-ValidPeBinary([string]$Path, [int]$MinBytes, [string]$Label) {
    if (-not (Test-Path -LiteralPath $Path)) {
        throw "$Label not found at '$Path'"
    }
    $fi = Get-Item -LiteralPath $Path
    if ($fi.Length -lt $MinBytes) {
        throw "$Label '$Path' is too small ($($fi.Length) bytes < $MinBytes)"
    }
    $fs = [System.IO.File]::OpenRead($Path)
    try {
        $hdr = New-Object byte[] 2
        [void]$fs.Read($hdr, 0, 2)
        if ($hdr[0] -ne 0x4D -or $hdr[1] -ne 0x5A) {
            throw "$Label '$Path' does not have a valid PE MZ header."
        }
    } finally {
        $fs.Dispose()
    }
}

function Build-ZipReadmeText([string]$Ver) {
    @(
        "=================================================================="
        "  LUTT-Coop v$Ver - Co-op & Quality-of-Life Mod for Light Up The Town"
        "  Target: Steam AppID 3419910 (v1.2.1 BuildID 27616768 / v1.2.0 BuildID 27239059, UE 5.4.4 Win64)"
        "=================================================================="
        ""
        "WHAT'S IN THIS ZIP"
        "  - LightUpTheTown/Binaries/Win64/winhttp.dll"
        "  - tools/macos/install-mac.command (CrossOver / Whisky / Kegworks / GPTK helper)"
        "  - README.txt and LICENSE"
        "  Everything runs from that single DLL without modifying game .pak"
        "  files or your single-player saves. Co-op worlds live separately"
        "  in SaveGames\Coop\."
        ""
        "DRAG-AND-DROP INSTALL (WINDOWS)"
        "  1. Make sure Light Up The Town is closed."
        "  2. Open your Steam install folder, usually:"
        "       C:\Program Files (x86)\Steam\steamapps\common\Light Up The Town\"
        "  3. Extract the 'LightUpTheTown' folder from this zip into that"
        "     directory so 'winhttp.dll' sits right next to:"
        "       LightUpTheTown\Binaries\Win64\LightUpTheTown-Win64-Shipping.exe"
        "  4. Launch the game through Steam as usual."
        ""
        "  Note: You can run LUTT-Coop-Setup.exe instead if you prefer an"
        "  installer that locates Steam, backs up solo saves, and copies"
        "  winhttp.dll for you."
        ""
        "STEAM DECK / LINUX (PROTON)"
        "  1. Extract 'LightUpTheTown' into your Light Up The Town folder"
        "     using the same layout as Windows above."
        "  2. In Steam -> Light Up The Town -> Properties -> General ->"
        "     Launch Options, add:"
        '       WINEDLLOVERRIDES="winhttp=n,b" %COMMAND%'
        "  3. Launch the game normally."
        ""
        "MACOS (CROSSOVER / WHISKY / KEGWORKS / GPTK HELPER)"
        "  Not a native Mac port, and untested on physical Mac hardware."
        "  1. Extract this zip somewhere convenient."
        "  2. Run: bash tools/macos/install-mac.command --d3dmetal"
        "     (pass --game-dir if auto-detection misses your bottle)."
        "  3. If D3DMetal hits shader or sky issues, try -dx11 in Steam"
        "     launch options inside the bottle."
        ""
        "WHAT'S NEW IN v$Ver"
        "  - Protocol v3 co-op networking for 2 to 8 players (everyone needs"
        "    v$Ver to play together; Steam invites, 6-char codes, LAN/Direct IP)."
        "  - Full Community Patch quality-of-life pack built right in:"
        "    Display/Performance presets (including bright-night Laptop/iGPU"
        "    and D3DMetalMac options), Decorating Picker with 66 styles,"
        "    expanded Gameplay options, uniform Pause menu, and Controls"
        "    Remapper for 134 actions with Xbox/PS/Nintendo/KB+M prompts."
        "  - Existing CommunityPatch\qol.toml settings auto-migrate to"
        "    %LOCALAPPDATA%\LightUpTheTown\Saved\CoopMod\qol.toml."
        ""
        "UNINSTALL"
        "  1. Close Light Up The Town."
        "  2. Delete LightUpTheTown\Binaries\Win64\winhttp.dll"
        "     (or run LUTT-Coop-Setup.exe --uninstall)."
        "  3. On Steam Deck/Linux, remove the WINEDLLOVERRIDES launch option."
        "  Your solo saves and original game files remain untouched."
        ""
        "SAVES, CONFIG & LOGS"
        "  Config / Logs: %LOCALAPPDATA%\LightUpTheTown\Saved\CoopMod\"
        "  Co-op Saves:   %LOCALAPPDATA%\LightUpTheTown\Saved\SaveGames\Coop\"
    ) -join "`n"
}

function Write-ZipFileEntry(
    [System.IO.Compression.ZipArchive]$Zip,
    [string]$EntryName,
    [string]$SourcePath,
    [switch]$NormalizeLf,
    [switch]$UnixExecutable
) {
    $entry = $Zip.CreateEntry($EntryName, [System.IO.Compression.CompressionLevel]::Optimal)
    if ($UnixExecutable) {
        $entry.ExternalAttributes = 0x81ED0000
    }
    $dstStream = $entry.Open()
    try {
        if ($NormalizeLf) {
            $raw = [System.IO.File]::ReadAllBytes($SourcePath)
            $text = [System.Text.Encoding]::UTF8.GetString($raw).Replace("`r`n", "`n")
            $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
            $bytes = $utf8NoBom.GetBytes($text)
            $dstStream.Write($bytes, 0, $bytes.Length)
        } else {
            $srcStream = [System.IO.File]::OpenRead($SourcePath)
            try {
                $srcStream.CopyTo($dstStream)
            } finally {
                $srcStream.Dispose()
            }
        }
    } finally {
        $dstStream.Dispose()
    }
}

function Write-ReleaseZip(
    [string]$ZipPath,
    [string]$DllPath,
    [string]$MacHelperPath,
    [string]$LicensePath,
    [string]$ReadmeText
) {
    Add-Type -AssemblyName System.IO.Compression
    $tmpZip = "$ZipPath.tmp.$PID"
    if (Test-Path -LiteralPath $tmpZip) {
        Remove-Item -LiteralPath $tmpZip -Force
    }
    try {
        $fs = [System.IO.File]::Create($tmpZip)
        try {
            $zip = New-Object System.IO.Compression.ZipArchive(
                $fs,
                [System.IO.Compression.ZipArchiveMode]::Create,
                $false
            )
            try {
                # Use forward slashes for cross-platform Windows, Linux, and macOS unzip
                Write-ZipFileEntry -Zip $zip -EntryName "LightUpTheTown/Binaries/Win64/winhttp.dll" -SourcePath $DllPath
                Write-ZipFileEntry -Zip $zip -EntryName "tools/macos/install-mac.command" -SourcePath $MacHelperPath -NormalizeLf -UnixExecutable

                $readmeEntry = $zip.CreateEntry("README.txt", [System.IO.Compression.CompressionLevel]::Optimal)
                $readmeStream = $readmeEntry.Open()
                try {
                    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
                    $bytes = $utf8NoBom.GetBytes($ReadmeText + "`n")
                    $readmeStream.Write($bytes, 0, $bytes.Length)
                } finally {
                    $readmeStream.Dispose()
                }

                Write-ZipFileEntry -Zip $zip -EntryName "LICENSE" -SourcePath $LicensePath -NormalizeLf
            } finally {
                $zip.Dispose()
            }
        } finally {
            $fs.Dispose()
        }
        [System.IO.File]::Move($tmpZip, $ZipPath, $true)
    } catch {
        if (Test-Path -LiteralPath $tmpZip) {
            Remove-Item -LiteralPath $tmpZip -Force -ErrorAction SilentlyContinue
        }
        throw
    }
}

function Assert-ZipEntries([string]$ZipPath, [string[]]$ExpectedEntries) {
    Add-Type -AssemblyName System.IO.Compression
    $fs = [System.IO.File]::OpenRead($ZipPath)
    try {
        $zip = New-Object System.IO.Compression.ZipArchive($fs, [System.IO.Compression.ZipArchiveMode]::Read, $false)
        try {
            $names = @($zip.Entries | ForEach-Object { $_.FullName })
            foreach ($exp in $ExpectedEntries) {
                if ($names -notcontains $exp) {
                    throw "Release zip '$ZipPath' is missing expected entry '$exp' (found: $($names -join ', '))"
                }
            }
            return $names
        } finally {
            $zip.Dispose()
        }
    } finally {
        $fs.Dispose()
    }
}

if ([string]::IsNullOrWhiteSpace($Version)) {
    $Version = Get-CrateVersion $DllCargoToml
}
if ([string]::IsNullOrWhiteSpace($DistDir)) {
    $DistDir = Join-Path $RepoRoot "dist"
}
$PythonExe = Resolve-PythonExe $Python

$ZipName = "LUTT-Coop-v$Version.zip"
$InstallerName = "LUTT-Coop-Setup.exe"
$SumsName = "SHA256SUMS.txt"

$DistZip = Join-Path $DistDir $ZipName
$DistInstaller = Join-Path $DistDir $InstallerName
$DistSums = Join-Path $DistDir $SumsName
$ReadmeText = Build-ZipReadmeText $Version

if (-not (Test-Path -LiteralPath $MacHelperSrc)) {
    throw "macOS helper script not found at '$MacHelperSrc'"
}
if (-not (Test-Path -LiteralPath $LicenseSrc)) {
    throw "LICENSE file not found at '$LicenseSrc'"
}
if (-not (Test-Path -LiteralPath $AuditPeScript)) {
    throw "PE validator script not found at '$AuditPeScript'"
}

if ($DryRun) {
    $plan = [ordered]@{
        ok             = $true
        dry_run        = $true
        version        = $Version
        repo_root      = $RepoRoot
        python         = $PythonExe
        skip_build     = [bool]$SkipBuild
        steps          = @(
            "cargo build --release -p lutt-coop-dll",
            "$PythonExe scripts/audit_pe.py --edition coop --expected-version $Version --dll target/release/winhttp.dll",
            "LUTT_EMBED_DLL_PATH=$TargetDll LUTT_REQUIRE_REAL_DLL=1 cargo build --release -p lutt-installer --bin LUTT-Coop-Setup",
            "Emit $DistZip (entries: LightUpTheTown/Binaries/Win64/winhttp.dll, tools/macos/install-mac.command, README.txt, LICENSE)",
            "Emit $DistInstaller",
            "Emit $DistSums (for $ZipName, $InstallerName, winhttp.dll)"
        )
        outputs        = [ordered]@{
            zip         = $DistZip
            installer   = $DistInstaller
            sha256sums  = $DistSums
        }
        readme_checks  = [ordered]@{
            has_drag_and_drop = ($ReadmeText -match "DRAG-AND-DROP")
            has_uninstall     = ($ReadmeText -match "UNINSTALL")
            has_proton_flag   = ($ReadmeText.Contains('WINEDLLOVERRIDES="winhttp=n,b" %COMMAND%'))
            has_macos_note    = ($ReadmeText -match "install-mac.command")
        }
    }
    $plan | ConvertTo-Json -Depth 5
    exit 0
}

Push-Location $RepoRoot
try {
    # 1. Build release winhttp.dll
    if (-not $SkipBuild) {
        Write-Host "[package_release] Building release lutt-coop-dll (winhttp.dll)..."
        & cargo build --release -p lutt-coop-dll
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build --release -p lutt-coop-dll failed with exit code $LASTEXITCODE"
        }
    }
    Assert-ValidPeBinary -Path $TargetDll -MinBytes 65536 -Label "winhttp.dll"
    $DllSha256 = Get-FileSha256Lower $TargetDll
    $DllBytes = (Get-Item -LiteralPath $TargetDll).Length

    # 2. Validate PE exports, ordinals, edition marker, and imports via scripts/audit_pe.py
    Write-Host "[package_release] Checking PE exports/imports of winhttp.dll..."
    $auditRaw = & $PythonExe $AuditPeScript --edition coop --expected-version $Version --dll $TargetDll
    if ($LASTEXITCODE -ne 0) {
        throw "audit_pe.py failed (exit $LASTEXITCODE): $auditRaw"
    }
    $auditJson = ($auditRaw -join "`n") | ConvertFrom-Json
    if (-not $auditJson.ok -or $auditJson.export_count -ne 70 -or -not $auditJson.ordinal_exact_match -or -not $auditJson.marker_found) {
        throw "PE validation failed: $($auditRaw -join ' ')"
    }

    # 3. Build LUTT-Coop-Setup.exe with verified real winhttp.dll embedded
    if (-not $SkipBuild) {
        Write-Host "[package_release] Building release LUTT-Coop-Setup.exe with embedded winhttp.dll..."
        $prevEmbedPath = $env:LUTT_EMBED_DLL_PATH
        $prevRequireReal = $env:LUTT_REQUIRE_REAL_DLL
        try {
            $env:LUTT_EMBED_DLL_PATH = $TargetDll
            $env:LUTT_REQUIRE_REAL_DLL = "1"
            & cargo build --release -p lutt-installer --bin LUTT-Coop-Setup
            if ($LASTEXITCODE -ne 0) {
                throw "cargo build --release -p lutt-installer --bin LUTT-Coop-Setup failed with exit code $LASTEXITCODE"
            }
        } finally {
            if ($null -eq $prevEmbedPath) { Remove-Item Env:LUTT_EMBED_DLL_PATH -ErrorAction SilentlyContinue } else { $env:LUTT_EMBED_DLL_PATH = $prevEmbedPath }
            if ($null -eq $prevRequireReal) { Remove-Item Env:LUTT_REQUIRE_REAL_DLL -ErrorAction SilentlyContinue } else { $env:LUTT_REQUIRE_REAL_DLL = $prevRequireReal }
        }
    }
    Assert-ValidPeBinary -Path $TargetInstaller -MinBytes $DllBytes -Label "LUTT-Coop-Setup.exe"
    $InstallerSrcSha256 = Get-FileSha256Lower $TargetInstaller

    # Smoke-check installer CLI --version (headless, 0 windows)
    $verOut = & $TargetInstaller --version
    if ($LASTEXITCODE -ne 0) {
        throw "LUTT-Coop-Setup.exe --version failed (exit $LASTEXITCODE): $verOut"
    }

    # 4. Emit dist/ artifacts atomically
    New-Item -ItemType Directory -Path $DistDir -Force | Out-Null

    Write-Host "[package_release] Creating $DistZip..."
    Write-ReleaseZip -ZipPath $DistZip -DllPath $TargetDll -MacHelperPath $MacHelperSrc -LicensePath $LicenseSrc -ReadmeText $ReadmeText
    $zipEntries = Assert-ZipEntries -ZipPath $DistZip -ExpectedEntries @(
        "LightUpTheTown/Binaries/Win64/winhttp.dll",
        "tools/macos/install-mac.command",
        "README.txt",
        "LICENSE"
    )
    $ZipSha256 = Get-FileSha256Lower $DistZip
    $ZipBytes = (Get-Item -LiteralPath $DistZip).Length

    Write-Host "[package_release] Copying $DistInstaller..."
    $tmpExe = "$DistInstaller.tmp.$PID"
    try {
        Copy-Item -LiteralPath $TargetInstaller -Destination $tmpExe -Force
        [System.IO.File]::Move($tmpExe, $DistInstaller, $true)
    } catch {
        if (Test-Path -LiteralPath $tmpExe) {
            Remove-Item -LiteralPath $tmpExe -Force -ErrorAction SilentlyContinue
        }
        throw
    }
    $InstallerSha256 = Get-FileSha256Lower $DistInstaller
    if ($InstallerSha256 -ne $InstallerSrcSha256) {
        throw "Copied LUTT-Coop-Setup.exe SHA-256 mismatch ($InstallerSha256 != $InstallerSrcSha256)"
    }
    $InstallerBytes = (Get-Item -LiteralPath $DistInstaller).Length

    # 5. Emit SHA256SUMS.txt (<sha256_lower>  <filename> for zip, exe, winhttp.dll)
    $sumsLines = @(
        "$ZipSha256  $ZipName",
        "$InstallerSha256  $InstallerName",
        "$DllSha256  winhttp.dll"
    )
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($DistSums, ($sumsLines -join "`n") + "`n", $utf8NoBom)

    $summary = [ordered]@{
        ok             = $true
        version        = $Version
        dist_dir       = $DistDir
        pe_audit_ok    = [bool]$auditJson.ok
        pe_exports     = [int]$auditJson.export_count
        marker_found   = [bool]$auditJson.marker_found
        installer_ver  = ($verOut -join " ").Trim()
        zip_entries    = $zipEntries
        artifacts      = [ordered]@{
            zip = [ordered]@{
                path   = $DistZip
                bytes  = $ZipBytes
                sha256 = $ZipSha256
            }
            installer = [ordered]@{
                path   = $DistInstaller
                bytes  = $InstallerBytes
                sha256 = $InstallerSha256
            }
            winhttp_dll = [ordered]@{
                path   = $TargetDll
                bytes  = $DllBytes
                sha256 = $DllSha256
            }
            sha256sums = [ordered]@{
                path  = $DistSums
                lines = $sumsLines
            }
        }
    }
    $summary | ConvertTo-Json -Depth 5
} finally {
    Pop-Location
}

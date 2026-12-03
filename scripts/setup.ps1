<#
.SYNOPSIS
    Takes a fresh Windows PC from a clone of this repository to a working Foxhound.exe.

.DESCRIPTION
    Six steps, each of which looks first and skips what is already done, so the script is safe to run again:
      1. Tools: winget, Git, rustup and the toolchain named in rust-toolchain.toml, Visual Studio 2022 Build Tools
         with the C++ workload (including the half-installed case: files present, but Visual Studio never
         registered them).
      2. Build: scripts\build-launcher.ps1 -Package, which writes target\foxhound-windows-x64.
      3. The game folder: refused inside the repository; its .exe is compared with the retail build foxhound
         patches (victory.exe inspect).
      4. NVIDIA Streamline (DLSS, Frame Generation): optional, only after you accept NVIDIA's licence. The zip's
         SHA-256 and every DLL's signature are checked before VICTORY_STREAMLINE_DIR is set.
      5. PC checks: AVX2, RAM + page file, GPU scheduling, the NVIDIA driver, free space. These are reported with
         the fix; nothing here is changed.
      6. A desktop shortcut and the first start, both optional, then a summary.

    Run it from PowerShell or cmd, not Git Bash:
        powershell -ExecutionPolicy Bypass -File scripts\setup.ps1

.PARAMETER Check
    Report only: nothing is installed, built, downloaded or changed. -WhatIf does the same.
.PARAMETER Yes
    No questions: every offered install, build, setting and shortcut is accepted. It does not accept NVIDIA's
    licence (use -AcceptNvidiaLicense) and does not start the game (use -Play).
.PARAMETER GameDir
    The folder that holds your copy of the title's .exe (or the folder above it).
.PARAMETER CacheDir
    foxhound's cache folder, if you chose another than %LOCALAPPDATA%\victory\cache. Only used for the free-space
    check.
.PARAMETER StreamlineDir
    Where to unpack NVIDIA's Streamline SDK. Default: %LOCALAPPDATA%\foxhound\streamline-sdk-v2.14.16.
.PARAMETER AcceptNvidiaLicense
    You have read and accept NVIDIA's RTX SDK licence, so Streamline may be downloaded without asking.
.PARAMETER SkipStreamline
    Leave out step 4.
.PARAMETER SkipBuild
    Leave out step 2.
.PARAMETER Rebuild
    Build even when target\foxhound-windows-x64 looks newer than the sources.
.PARAMETER Play
    Start Foxhound.exe with the game folder at the end.

.EXAMPLE
    .\scripts\setup.ps1 -Check -GameDir E:\Games\Title
.EXAMPLE
    .\scripts\setup.ps1 -Yes -AcceptNvidiaLicense -GameDir E:\Games\Title -Play
#>
[CmdletBinding(SupportsShouldProcess)]
param(
    [switch]$Check,
    [switch]$Yes,
    [string]$GameDir,
    [string]$CacheDir,
    [string]$StreamlineDir,
    [switch]$AcceptNvidiaLicense,
    [switch]$SkipStreamline,
    [switch]$SkipBuild,
    [switch]$Rebuild,
    [switch]$Play
)

Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'    # Invoke-WebRequest is many times slower with its progress bar

$repo = Split-Path $PSScriptRoot -Parent
$dry = $Check -or $WhatIfPreference
$package = Join-Path $repo 'target\foxhound-windows-x64'

# What RAM + page file must reach (CLAUDE.md step 4; the launcher uses the same number).
$neededGb = 52
# NVIDIA's Streamline SDK: the release foxhound is built against, and the start of its zip's SHA-256.
$slVersion = '2.14.16'
$slZipName = "streamline-sdk-v$slVersion.zip"
$slUrl = "https://github.com/NVIDIA-RTX/Streamline/releases/download/v$slVersion/$slZipName"
$slShaPrefix = '32041e51db0c'
$slLicence = 'https://github.com/NVIDIA-RTX/Streamline/blob/main/license.txt'
# Microsoft's signed Visual Studio 2022 Build Tools bootstrapper.
$vsBootstrapper = 'https://aka.ms/vs/17/release/vs_BuildTools.exe'
$vsWorkload = @('--add', 'Microsoft.VisualStudio.Workload.VCTools', '--includeRecommended')

$done = New-Object System.Collections.Generic.List[string]
$skipped = New-Object System.Collections.Generic.List[string]
$todo = New-Object System.Collections.Generic.List[string]

function Write-Step([string]$text) { Write-Host ''; Write-Host "== $text" -ForegroundColor Cyan }
function Write-Ok([string]$text) { Write-Host "   ok    $text" -ForegroundColor Green }
function Write-Note([string]$text) { Write-Host "   ..    $text" }
function Write-Warn([string]$text) { Write-Host "   !!    $text" -ForegroundColor Yellow }
function Write-Fix([string]$text) { Write-Host "         fix: $text" -ForegroundColor Yellow }
function Write-Would([string]$text) { Write-Host "   (check) would $text" -ForegroundColor DarkGray }

# Asks a yes/no question. -Yes answers yes; -Check never asks and answers no; without a console it answers no.
function Confirm-Step([string]$question) {
    if ($dry) { return $false }
    if ($Yes) { return $true }
    if (-not [Environment]::UserInteractive) { return $false }
    try { $a = Read-Host "   $question [y/N]" } catch { return $false }
    return $a -match '^(y|yes)$'
}

# PATH as Windows has it now (machine, then user), plus cargo's folder: installs made by this script change the
# registry, not this process.
function Update-SessionPath {
    $machine = [Environment]::GetEnvironmentVariable('Path', 'Machine')
    $user = [Environment]::GetEnvironmentVariable('Path', 'User')
    $env:Path = (@($machine, $user) | Where-Object { $_ }) -join ';'
    $cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
    if ((Test-Path $cargoBin) -and ($env:Path -notlike "*$cargoBin*")) { $env:Path = "$cargoBin;$env:Path" }
}

function Find-Tool([string]$name) {
    $c = Get-Command $name -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($c) { return $c.Source }
    return $null
}

# True when `path` is the repository or inside it.
function Test-InRepo([string]$path) {
    $full = [IO.Path]::GetFullPath($path).TrimEnd('\')
    $root = [IO.Path]::GetFullPath($repo).TrimEnd('\')
    return $full -ieq $root -or $full.StartsWith("$root\", [StringComparison]::OrdinalIgnoreCase)
}

function Invoke-Winget([string]$id, [string[]]$extra) {
    $wingetArgs = @('install', '--id', $id, '--exact', '--source', 'winget', '--accept-source-agreements', '--accept-package-agreements') + $extra
    Write-Note "winget $($wingetArgs -join ' ')"
    & winget @wingetArgs
    return $LASTEXITCODE
}

# Free and total GB of a drive letter ("C:"), null when unreadable.
function Get-DriveGb([string]$drive) {
    try {
        $d = New-Object IO.DriveInfo $drive
        return @([math]::Round($d.AvailableFreeSpace / 1GB, 1), [math]::Round($d.TotalSize / 1GB, 1))
    } catch { return $null }
}

# "SSD", "HDD" or "unknown" for a drive letter ("C:").
function Get-DriveMedia([string]$drive) {
    try {
        $disk = Get-Partition -DriveLetter $drive.Substring(0, 1) -ErrorAction Stop | Get-Disk -ErrorAction Stop
        $pd = Get-PhysicalDisk -ErrorAction Stop | Where-Object { $_.DeviceId -eq [string]$disk.Number } | Select-Object -First 1
        if ($pd -and $pd.MediaType -eq 'SSD') { return 'SSD' }
        if ($pd -and $pd.MediaType -eq 'HDD') { return 'HDD' }
    } catch { }
    return 'unknown'
}

# The title's .exe in `folder` or one folder below, as the launcher finds it: the only .exe, or the only game*.exe.
function Find-GameExe([string]$folder) {
    foreach ($dir in @($folder) + @(Get-ChildItem -LiteralPath $folder -Directory -ErrorAction SilentlyContinue | ForEach-Object { $_.FullName })) {
        $exes = @(Get-ChildItem -LiteralPath $dir -Filter *.exe -File -ErrorAction SilentlyContinue)
        if ($exes.Count -eq 1) { return $exes[0].FullName }
        $games = @($exes | Where-Object { $_.Name -like 'game*' })
        if ($games.Count -eq 1) { return $games[0].FullName }
    }
    return $null
}

# Runs a program and returns its output and error lines as text. (Windows PowerShell turns a program's error
# stream into errors, which would stop this script, and victory.exe writes its log there.)
function Invoke-Program([string]$exe, [string[]]$arguments) {
    $eap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try { return @(& $exe @arguments 2>&1 | ForEach-Object { "$_" }) }
    finally { $ErrorActionPreference = $eap }
}

# The newest victory.exe this repository has built: the release folder's first.
function Find-Victory {
    foreach ($p in @("$package\victory.exe", "$repo\target\release\victory.exe", "$repo\target\dist\dist\victory.exe")) {
        if (Test-Path $p) { return $p }
    }
    return $null
}

# The DLLs of a Streamline bin\x64 folder whose signature is not valid or not NVIDIA's; empty when all pass.
function Get-BadSignature([string]$dir) {
    $bad = @()
    foreach ($dll in Get-ChildItem -LiteralPath $dir -Filter *.dll -File) {
        $s = Get-AuthenticodeSignature -LiteralPath $dll.FullName
        $subject = if ($s.SignerCertificate) { $s.SignerCertificate.Subject } else { '' }
        if ($s.Status -ne 'Valid' -or $subject -notmatch '^CN=NVIDIA Corporation,') { $bad += "$($dll.Name) ($($s.Status), $subject)" }
    }
    return $bad
}

if ($env:MSYSTEM) {
    Write-Warn "This looks like Git Bash ($env:MSYSTEM). Its /usr/bin/link shadows MSVC's link.exe, and cargo then fails with 'link: extra operand'."
    Write-Fix 'run this script from PowerShell or cmd: powershell -ExecutionPolicy Bypass -File scripts\setup.ps1'
}
if ($dry) { Write-Host 'Check only: nothing is installed, built, downloaded or changed.' -ForegroundColor DarkGray }
Update-SessionPath

# ---------------------------------------------------------------------------------------------------------------
Write-Step '1. Tools'
$winget = Find-Tool 'winget'
if ($winget) { Write-Ok "winget: $winget" }
else {
    Write-Warn 'winget is missing, so tools cannot be installed for you.'
    Write-Fix "install 'App Installer' from the Microsoft Store, open a new PowerShell window and run this script again"
    $todo.Add('Install App Installer (winget) from the Microsoft Store')
}

# Git and rustup: present, or installed with winget.
foreach ($tool in @(@{ Exe = 'git'; Id = 'Git.Git'; Name = 'Git' }, @{ Exe = 'rustup'; Id = 'Rustlang.Rustup'; Name = 'rustup' })) {
    $found = Find-Tool $tool.Exe
    if ($found) { Write-Ok "$($tool.Name): $found"; $skipped.Add("$($tool.Name): already installed"); continue }
    if ($dry) { Write-Would "install $($tool.Name) with winget ($($tool.Id))"; continue }
    if (-not $winget) { $todo.Add("Install $($tool.Name)"); continue }
    if (Confirm-Step "$($tool.Name) is missing. Install it with winget?") {
        $code = Invoke-Winget $tool.Id @()
        Update-SessionPath
        if (Find-Tool $tool.Exe) { Write-Ok "$($tool.Name) installed"; $done.Add("Installed $($tool.Name)") }
        else { Write-Warn "winget ended with $code and $($tool.Exe) is still not found."; $todo.Add("Install $($tool.Name) (winget install $($tool.Id)), then open a new window") }
    } else { $todo.Add("Install $($tool.Name): winget install $($tool.Id)") }
}

# The toolchain rust-toolchain.toml names (cargo would fetch it on first use; done here so the build's first
# minutes are not a silent download).
$channel = $null
$toml = Join-Path $repo 'rust-toolchain.toml'
if (Test-Path $toml) {
    $m = Select-String -LiteralPath $toml -Pattern '^\s*channel\s*=\s*"([^"]+)"' | Select-Object -First 1
    if ($m) { $channel = $m.Matches[0].Groups[1].Value }
}
$rustup = Find-Tool 'rustup'
if (-not $channel) { Write-Warn 'rust-toolchain.toml names no channel; cargo will pick one itself.' }
elseif (-not $rustup) { Write-Note "Rust ${channel}: waits for rustup" }
else {
    $have = (Invoke-Program $rustup @('toolchain', 'list')) -match "^$([regex]::Escape($channel))-"
    if ($have) { Write-Ok "Rust $channel installed"; $skipped.Add("Rust ${channel}: already installed") }
    elseif ($dry) { Write-Would "rustup toolchain install $channel (minimal, rustfmt, clippy, x86_64-pc-windows-msvc)" }
    elseif (Confirm-Step "Install Rust $channel (about 300 MB)?") {
        & $rustup toolchain install $channel --profile minimal -c rustfmt -c clippy -t x86_64-pc-windows-msvc
        if ($LASTEXITCODE -eq 0) { Write-Ok "Rust $channel installed"; $done.Add("Installed Rust $channel") }
        else { $todo.Add("Install Rust: rustup toolchain install $channel") }
    } else { $todo.Add("Install Rust: rustup toolchain install $channel") }
}

# MSVC. vswhere lists only installs Visual Studio registered: a folder of files without registration (an install
# whose UAC prompt was declined or timed out) does not count, and winget then refuses the nonempty folder.
$vsRoot = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio'
$vswhere = Join-Path $vsRoot 'Installer\vswhere.exe'
function Get-Msvc {
    if (-not (Test-Path $vswhere)) { return $null }
    $p = Invoke-Program $vswhere @('-products', '*', '-requires', 'Microsoft.VisualStudio.Component.VC.Tools.x86.x64', '-property', 'installationPath')
    return @($p | Where-Object { $_ }) | Select-Object -First 1
}
# Folders under ...\2022 that hold files of Build Tools but are not a registered install.
function Get-OrphanBuildTools([string]$registered) {
    $base = Join-Path $vsRoot '2022'
    if (-not (Test-Path $base)) { return @() }
    return @(Get-ChildItem -LiteralPath $base -Directory | Where-Object {
            $_.FullName -ne $registered -and $_.Name -like 'BuildTools*' -and (Get-ChildItem -LiteralPath $_.FullName -Force | Select-Object -First 1)
        } | ForEach-Object { $_.FullName })
}
# Microsoft's bootstrapper, signature checked, run elevated into a folder of its own.
function Install-BuildToolsFresh {
    $base = Join-Path $vsRoot '2022'
    $n = 2
    while (Test-Path (Join-Path $base "BuildTools$n")) { $n++ }
    $target = Join-Path $base "BuildTools$n"
    $dl = Join-Path $env:TEMP ('foxhound-setup-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
    New-Item -ItemType Directory -Force $dl | Out-Null
    $exe = Join-Path $dl 'vs_BuildTools.exe'
    Write-Note "downloading $vsBootstrapper"
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    Invoke-WebRequest -UseBasicParsing -Uri $vsBootstrapper -OutFile $exe
    $sig = Get-AuthenticodeSignature -LiteralPath $exe
    $subject = if ($sig.SignerCertificate) { $sig.SignerCertificate.Subject } else { '' }
    if ($sig.Status -ne 'Valid' -or $subject -notmatch '^CN=Microsoft Corporation,') {
        Remove-Item -Recurse -Force $dl
        Write-Warn "The bootstrapper's signature is $($sig.Status) ($subject), not Microsoft's. It was deleted, not run."
        return $false
    }
    Write-Ok "bootstrapper signed by Microsoft ($($sig.Status))"
    Write-Note "installing into $target (accept the UAC prompt; this takes 5-15 minutes)"
    $vsArgs = @('--installPath', "`"$target`"") + $vsWorkload + @('--passive', '--norestart', '--wait')
    $p = Start-Process -FilePath $exe -ArgumentList $vsArgs -Verb RunAs -Wait -PassThru
    Remove-Item -Recurse -Force $dl -ErrorAction SilentlyContinue
    Write-Note "the bootstrapper ended with $($p.ExitCode) (0 is done, 3010 is done but wants a restart)"
    return $p.ExitCode -eq 0 -or $p.ExitCode -eq 3010
}

$msvc = Get-Msvc
if ($msvc) {
    Write-Ok "MSVC (C++ build tools): $msvc"
    $skipped.Add('Visual Studio Build Tools: already installed')
} else {
    $orphans = Get-OrphanBuildTools $null
    if ($orphans.Count -gt 0) {
        Write-Warn "Build Tools files are in $($orphans -join ', '), but Visual Studio never registered them (an install whose UAC prompt was declined or timed out). winget cannot reinstall into that folder."
        Write-Note 'The fix is a fresh install into a new folder with Microsoft''s signed bootstrapper.'
        if ($dry) { Write-Would "download $vsBootstrapper, check it is signed by Microsoft, and run it elevated into a new ...\2022\BuildTools<n>" }
        elseif (Confirm-Step 'Download Microsoft''s bootstrapper and install the C++ build tools into a new folder?') {
            if (Install-BuildToolsFresh) { $done.Add('Installed Visual Studio Build Tools into a fresh folder') }
        }
        if (-not $dry) { $todo.Add("Delete the unregistered folder(s) afterwards to free space: $($orphans -join ', ')") }
    } elseif ($dry) {
        Write-Would 'install Visual Studio 2022 Build Tools with the C++ workload (winget, about 6 GB; a UAC prompt to accept)'
    } elseif (-not $winget) {
        $todo.Add('Install Visual Studio 2022 Build Tools with "Desktop development with C++"')
    } elseif (Confirm-Step 'Install Visual Studio 2022 Build Tools with the C++ workload (about 6 GB)? Accept the UAC prompt that follows.') {
        Write-Note 'Accept the UAC prompt. If you decline it or it times out, the install half-happens; run this script again and it offers the fix.'
        $null = Invoke-Winget 'Microsoft.VisualStudio.2022.BuildTools' @('--override', "$($vsWorkload -join ' ') --passive --wait")
        $msvc = Get-Msvc
        if (-not $msvc -and (Get-OrphanBuildTools $null).Count -gt 0) {
            Write-Warn 'The install left files but no registered Visual Studio.'
            if (Confirm-Step 'Install again into a fresh folder with Microsoft''s signed bootstrapper?') { $null = Install-BuildToolsFresh }
        }
        if (Get-Msvc) { $done.Add('Installed Visual Studio Build Tools') }
    }
    if (-not $dry -and -not (Get-Msvc)) {
        Write-Warn 'No working MSVC yet; the build will fail to link.'
        $todo.Add('Install Visual Studio 2022 Build Tools with "Desktop development with C++" (see CLAUDE.md step 2)')
    } elseif (-not $dry) { Write-Ok "MSVC: $(Get-Msvc)" }
}
Update-SessionPath

# A coreutils link.exe ahead of MSVC's on PATH (Git's usr\bin added to PATH by hand, MSYS2, Cygwin).
$link = Get-Command link -CommandType Application -All -ErrorAction SilentlyContinue | Select-Object -First 1
if ($link -and $link.Source -match '\\usr\\bin\\link(\.exe)?$') {
    Write-Warn "PATH finds $($link.Source) first. If cargo cannot find Visual Studio it falls back to this one and fails with 'link: extra operand'."
    Write-Fix 'take that usr\bin folder off PATH, or run cargo from a shell without it; a registered MSVC (above) avoids it too'
}

# ---------------------------------------------------------------------------------------------------------------
Write-Step '2. Build'
$launcherExe = Join-Path $package 'Foxhound.exe'
$victoryExe = Join-Path $package 'victory.exe'
if ($SkipBuild) {
    Write-Note 'skipped (-SkipBuild)'
    $skipped.Add('Build: -SkipBuild')
} else {
    $built = (Test-Path $launcherExe) -and (Test-Path $victoryExe)
    $stale = $true
    if ($built) {
        # Newer than every source file and Cargo.lock: up to date.
        $packTime = @((Get-Item $launcherExe).LastWriteTimeUtc, (Get-Item $victoryExe).LastWriteTimeUtc) | Sort-Object | Select-Object -First 1
        $sources = @('apps', 'crates', 'launcher', 'xtask') | ForEach-Object { Join-Path $repo $_ } | Where-Object { Test-Path $_ }
        $newest = Get-ChildItem -LiteralPath $sources -Recurse -File -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -notmatch '\\target\\' } | Sort-Object LastWriteTimeUtc -Descending | Select-Object -First 1
        $lock = Get-Item (Join-Path $repo 'Cargo.lock')
        $stale = ($newest -and $newest.LastWriteTimeUtc -gt $packTime) -or $lock.LastWriteTimeUtc -gt $packTime
    }
    $running = @(Get-Process Foxhound, victory -ErrorAction SilentlyContinue | Where-Object { $_.Path -and (Test-InRepo $_.Path) })
    if ($built -and -not $stale -and -not $Rebuild) {
        Write-Ok "up to date: $package"
        $skipped.Add('Build: the release folder is newer than the sources')
    } elseif ($dry) {
        if ($built) { Write-Note "a build is there but older than the sources: $package" } else { Write-Note 'not built yet' }
        if ($running.Count -gt 0) { Write-Note "(close $(($running | ForEach-Object { $_.Path }) -join ', ') first: the build replaces those files)" }
        Write-Would 'run scripts\build-launcher.ps1 -Package (10-15 minutes the first time, about 10 GB in target\)'
    } elseif ($running.Count -gt 0) {
        Write-Warn "$(($running | ForEach-Object { $_.Path }) -join ', ') is running; the build replaces those files."
        $todo.Add('Close Foxhound and the game, then run this script again to build')
    } elseif (-not (Find-Tool 'cargo')) {
        Write-Warn 'cargo is not found; finish step 1 first.'
        $todo.Add('Build: install the tools, then run this script again')
    } elseif (Confirm-Step "Build foxhound now (10-15 minutes the first time)? This deletes and rewrites $package.") {
        $buildScript = Join-Path $PSScriptRoot 'build-launcher.ps1'
        & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $buildScript -Package
        if ($LASTEXITCODE -eq 0 -and (Test-Path $launcherExe) -and (Test-Path $victoryExe)) {
            Write-Ok "built: $package"
            $done.Add("Built $package")
        } else {
            Write-Warn 'The build failed; its messages are above.'
            Write-Fix "'link: extra operand' means Git Bash's link.exe was used: see step 1. Missing MSVC: see CLAUDE.md step 2."
            $todo.Add('Fix the build error above and run this script again')
        }
    } else { $todo.Add('Build: .\scripts\build-launcher.ps1 -Package') }
}
if (Test-Path $launcherExe) { Write-Note "release folder: $package" }

# ---------------------------------------------------------------------------------------------------------------
Write-Step '3. Your copy of the game'
$gameExe = $null
if (-not $GameDir) {
    # The folder the launcher already knows (%LOCALAPPDATA%\foxhound\launcher.ini, game_exe=...).
    $ini = Join-Path $env:LOCALAPPDATA 'foxhound\launcher.ini'
    if (Test-Path $ini) {
        $line = Select-String -LiteralPath $ini -Pattern '^game_exe=(.+)$' | Select-Object -First 1
        if ($line) {
            $known = $line.Matches[0].Groups[1].Value.Replace('\\', '\')
            if (Test-Path -LiteralPath $known) { $GameDir = Split-Path $known -Parent; Write-Note "from launcher.ini: $GameDir" }
        }
    }
}
if (-not $GameDir -and -not $dry -and -not $Yes -and [Environment]::UserInteractive) {
    try { $GameDir = Read-Host '   The folder that holds your copy of the title''s .exe (Enter to skip)' } catch { $GameDir = '' }
    $GameDir = $GameDir.Trim('"', ' ')
}
if (-not $GameDir) {
    Write-Note 'no game folder given; the launcher asks for it at its first start'
    $skipped.Add('Game folder: not given (-GameDir)')
} elseif (-not (Test-Path -LiteralPath $GameDir)) {
    Write-Warn "$GameDir does not exist."
    $todo.Add("Check the game folder: $GameDir")
    $GameDir = $null
} elseif (Test-InRepo $GameDir) {
    Write-Warn "$GameDir is inside the repository. Keep the game outside it (docs/asset-policy.md): nothing of the game may be committed."
    $todo.Add('Move the game out of the repository and give that folder')
    $GameDir = $null
} else {
    $GameDir = (Resolve-Path -LiteralPath $GameDir).Path
    $gameExe = if (Test-Path -LiteralPath $GameDir -PathType Leaf) { $GameDir } else { Find-GameExe $GameDir }
    if ($gameExe -and (Test-Path -LiteralPath $GameDir -PathType Leaf)) { $GameDir = Split-Path $gameExe -Parent }
    if (-not $gameExe) {
        Write-Warn "No single .exe (or game*.exe) in $GameDir or one folder below."
        $todo.Add("Give the folder that holds the title's .exe")
    } else {
        Write-Ok "game: $gameExe"
        # The retail build foxhound's patches know, read from the source at run time (no hash is kept here).
        $src = Join-Path $repo 'apps\victory\src\native_1440p.rs'
        $retail = $null
        $m = Select-String -LiteralPath $src -Pattern 'RETAIL_BUILD: &str = "([0-9a-f]+)"' | Select-Object -First 1
        if ($m) { $retail = $m.Matches[0].Groups[1].Value }
        $victory = Find-Victory
        if (-not $victory) {
            Write-Note 'no victory.exe built yet; the build check runs once step 2 is done'
        } elseif (-not $retail) {
            Write-Warn "RETAIL_BUILD was not found in $src; the build check is skipped."
        } else {
            Write-Note 'hashing the .exe (a few seconds)'
            $out = Invoke-Program $victory @('inspect', $gameExe)
            $hash = ($out | ForEach-Object { "$_" } | Select-String -Pattern '^blake3\s+([0-9a-f]+)' | Select-Object -First 1)
            if (-not $hash) {
                Write-Warn "victory.exe inspect gave no blake3 line: $(($out | Select-Object -First 3) -join ' ')"
            } else {
                $h = $hash.Matches[0].Groups[1].Value
                if ($h -eq $retail) {
                    Write-Ok "the retail build foxhound patches (blake3 $($h.Substring(0, 12))...)"
                } else {
                    Write-Warn "blake3 $($h.Substring(0, 12))... is not the retail build $($retail.Substring(0, 12))... foxhound's 1440p, upscaler and frame-rate patches will leave this copy alone."
                    Write-Fix 'if the .exe was patched in place (an FPS patch, for example), copy the unchanged one back'
                    $todo.Add('The game .exe differs from the retail build: the 1440p, upscaler and frame-rate patches stay off')
                }
            }
        }
    }
}

# ---------------------------------------------------------------------------------------------------------------
Write-Step '4. NVIDIA Streamline (DLSS, Frame Generation)'
if (-not $StreamlineDir) { $StreamlineDir = Join-Path $env:LOCALAPPDATA "foxhound\streamline-sdk-v$slVersion" }
$slBin = $null
if ($SkipStreamline) {
    Write-Note 'skipped (-SkipStreamline)'
    $skipped.Add('Streamline: -SkipStreamline')
} else {
    # Already there: the user variable, a streamline folder beside Foxhound.exe, or -StreamlineDir.
    $candidates = @([Environment]::GetEnvironmentVariable('VICTORY_STREAMLINE_DIR', 'User'), (Join-Path $package 'streamline'), $StreamlineDir) | Where-Object { $_ }
    foreach ($c in $candidates) {
        if (-not (Test-Path -LiteralPath $c)) { continue }
        $dll = Get-ChildItem -LiteralPath $c -Recurse -Filter sl.interposer.dll -File -ErrorAction SilentlyContinue | Where-Object { $_.DirectoryName -match '\\bin\\x64$' -or $_.DirectoryName -eq $c } | Select-Object -First 1
        if ($dll) { $slBin = $dll.DirectoryName; break }
    }
    if ($slBin) {
        $bad = @(Get-BadSignature $slBin)
        if ($bad.Count -gt 0) {
            Write-Warn "Streamline in $slBin has DLLs that are not validly signed by NVIDIA: $($bad -join '; ')"
            $todo.Add("Replace the Streamline folder $slBin with a fresh download")
            $slBin = $null
        } else {
            Write-Ok "Streamline: $slBin (every DLL signed by NVIDIA)"
            $skipped.Add('Streamline: already there')
        }
    } else {
        Write-Note "NVIDIA's licence does not let foxhound ship Streamline, so it is downloaded from NVIDIA's GitHub release for you, once you accept the licence:"
        Write-Note "  $slLicence  (NVIDIA RTX SDKs licence)"
        if (Test-InRepo $StreamlineDir) {
            Write-Warn "-StreamlineDir $StreamlineDir is inside the repository; choose a folder outside it."
            $todo.Add('Choose a Streamline folder outside the repository')
        } elseif ($dry) {
            Write-Would "download $slUrl, check its SHA-256 starts with $slShaPrefix, unpack it to $StreamlineDir, check every DLL is signed by NVIDIA, and set VICTORY_STREAMLINE_DIR for your user"
        } else {
            $accepted = $AcceptNvidiaLicense
            if (-not $accepted -and -not $Yes -and [Environment]::UserInteractive) {
                try { $a = Read-Host '   Type "yes" if you have read and accept NVIDIA''s licence (anything else skips DLSS)' } catch { $a = '' }
                $accepted = $a -eq 'yes'
            }
            if (-not $accepted) {
                Write-Note 'skipped: the licence was not accepted (-AcceptNvidiaLicense). The game runs without DLSS and Frame Generation.'
                $skipped.Add('Streamline: licence not accepted')
            } else {
                $dlDir = Join-Path $env:LOCALAPPDATA 'foxhound\downloads'
                New-Item -ItemType Directory -Force $dlDir | Out-Null
                $zip = Join-Path $dlDir $slZipName
                $ok = $false
                if (Test-Path $zip) {
                    $ok = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant().StartsWith($slShaPrefix)
                    if ($ok) { Write-Ok "already downloaded: $zip" } else { Remove-Item -LiteralPath $zip -Force }
                }
                if (-not $ok) {
                    Write-Note "downloading $slUrl (about 280 MB)"
                    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
                    try { Invoke-WebRequest -UseBasicParsing -Uri $slUrl -OutFile $zip } catch { Write-Warn "download failed: $($_.Exception.Message)" }
                    if (Test-Path $zip) {
                        $sha = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
                        $ok = $sha.StartsWith($slShaPrefix)
                        if ($ok) { Write-Ok "SHA-256 $($sha.Substring(0, 12))... matches the release" }
                        else { Write-Warn "SHA-256 $($sha.Substring(0, 12))... is not the release's $slShaPrefix...; the zip was deleted."; Remove-Item -LiteralPath $zip -Force }
                    }
                }
                if ($ok) {
                    if ((Test-Path $StreamlineDir) -and (Get-ChildItem -LiteralPath $StreamlineDir -Force | Select-Object -First 1)) {
                        Write-Warn "$StreamlineDir is not empty and holds no Streamline bin\x64; empty it or give another -StreamlineDir."
                        $todo.Add("Empty $StreamlineDir or choose another -StreamlineDir")
                    } else {
                        Write-Note "unpacking to $StreamlineDir"
                        Expand-Archive -LiteralPath $zip -DestinationPath $StreamlineDir -Force
                        $dll = Get-ChildItem -LiteralPath $StreamlineDir -Recurse -Filter sl.interposer.dll -File | Where-Object { $_.DirectoryName -match '\\bin\\x64$' } | Select-Object -First 1
                        if (-not $dll) { Write-Warn 'no bin\x64\sl.interposer.dll in the zip'; $todo.Add('Streamline: the zip held no bin\x64') }
                        else {
                            $bad = @(Get-BadSignature $dll.DirectoryName)
                            if ($bad.Count -gt 0) {
                                Write-Warn "DLLs not validly signed by NVIDIA: $($bad -join '; '). VICTORY_STREAMLINE_DIR is not set."
                                $todo.Add("Streamline's DLLs failed the signature check; delete $StreamlineDir")
                            } else {
                                $slBin = $dll.DirectoryName
                                Write-Ok "every DLL in $slBin is signed by NVIDIA"
                                $done.Add("Downloaded and checked Streamline into $slBin")
                            }
                        }
                    }
                } else { $todo.Add("Streamline: download $slZipName by hand from github.com/NVIDIA-RTX/Streamline/releases") }
            }
        }
    }
    # The user variable the launcher and victory.exe read.
    if ($slBin) {
        $current = [Environment]::GetEnvironmentVariable('VICTORY_STREAMLINE_DIR', 'User')
        if ($current -eq $slBin) { Write-Ok "VICTORY_STREAMLINE_DIR is set for your user" }
        elseif ($slBin -eq (Join-Path $package 'streamline')) { Write-Note 'found beside Foxhound.exe (note: a -Package build deletes that folder)' }
        elseif ($dry) { Write-Would "set VICTORY_STREAMLINE_DIR=$slBin for your user (now: $(if ($current) { $current } else { 'unset' }))" }
        elseif (Confirm-Step "Set VICTORY_STREAMLINE_DIR=$slBin for your user?") {
            [Environment]::SetEnvironmentVariable('VICTORY_STREAMLINE_DIR', $slBin, 'User')
            $done.Add("Set VICTORY_STREAMLINE_DIR=$slBin")
        } else { $todo.Add("Point the launcher's Streamline folder at $slBin") }
        $env:VICTORY_STREAMLINE_DIR = $slBin
        # DLSS on the card, without the game.
        $victory = Find-Victory
        if ($victory) {
            Write-Note 'victory.exe upscaler-check --device'
            $out = Invoke-Program $victory @('upscaler-check', '--device')
            $out | Select-Object -Last 12 | ForEach-Object { Write-Host "         $($_ -replace '^\d{4}-\d\d-\d\dT\S+\s+', '')" }
            if ($LASTEXITCODE -eq 0) { Write-Ok 'upscaler check passed' }
            else { Write-Warn "upscaler check ended with $LASTEXITCODE"; $todo.Add('DLSS check failed: see victory.exe upscaler-check --device') }
            if ($out -match 'hardware scheduling disabled') { Write-Fix 'turn on hardware-accelerated GPU scheduling (step 5) and restart' }
        } else { Write-Note 'upscaler check waits for the build' }
    }
}

# ---------------------------------------------------------------------------------------------------------------
Write-Step '5. This PC (reported only; nothing is changed)'
# AVX2: Windows' own answer (PF_AVX2_INSTRUCTIONS_AVAILABLE, 40).
try {
    if (-not ('FoxhoundSetup.Cpu' -as [type])) {
        Add-Type -Namespace FoxhoundSetup -Name Cpu -MemberDefinition '[DllImport("kernel32.dll")] public static extern bool IsProcessorFeaturePresent(uint feature);'
    }
    $cpuName = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name.Trim()
    if ([FoxhoundSetup.Cpu]::IsProcessorFeaturePresent(40)) { Write-Ok "AVX2: $cpuName" }
    else { Write-Warn "Windows reports no AVX2 on $cpuName; foxhound needs it."; $todo.Add('The CPU has no AVX2 (or Windows is too old to say)') }
} catch { Write-Note "AVX2 could not be checked: $($_.Exception.Message)" }

# RAM + page file, in whole GB as the launcher compares them (32 GB of RAM reads as 31.9). A fixed page file counts with its maximum; one Windows manages grows only as far as its drive's
# free space and Windows' cap (3x RAM, at most an eighth of the drive) let it, as the launcher reckons.
$ramGb = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB, 1)
$os = Get-CimInstance Win32_OperatingSystem
$limitGb = [math]::Round($os.TotalVirtualMemorySize / 1MB, 1)
$files = $null
try { $files = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management' -Name PagingFiles -ErrorAction Stop).PagingFiles } catch { }
$entries = @($files | Where-Object { $_ -and $_.Trim() } | ForEach-Object { , ($_.Trim() -split '\s+') })
$managed = @($entries | Where-Object { $_[0].StartsWith('?') -or $_.Count -lt 3 -or ($_[1] -eq '0' -and $_[2] -eq '0') })
$fixed = @($entries | Where-Object { -not ($_[0].StartsWith('?') -or $_.Count -lt 3 -or ($_[1] -eq '0' -and $_[2] -eq '0')) })
function Test-PageEnough([double]$gb) { [math]::Round($gb, [MidpointRounding]::AwayFromZero) -ge $neededGb }
# The launcher's wording (launcher\PageFile.cs).
function Write-PageWarn([double]$gb, [string]$sum) {
    $whole = [math]::Round($gb, [MidpointRounding]::AwayFromZero)
    Write-Warn "Page file: Windows can give programs at most $whole GB of memory on this PC: $sum. That is $($neededGb - $whole) GB under the $neededGb GB Foxhound asks for. This is a Windows setting, not a mistake in Foxhound's setup."
    if ($whole -ge 49) { Write-Note 'What it means: the game can start and may run fine (the test PC used up to 49 GB while playing). If Windows runs out, the game closes with "Failed to allocate".' }
    else { Write-Note 'What it means: the game can start, but it will probably close with "Failed to allocate" (the test PC used up to 49 GB while playing).' }
    Write-Fix $pageFix
}
$pageFix = "in the launcher press 'Check this PC', then 'Fix page file...' (it shows the change and asks first), and restart Windows. By hand: Start, type 'View advanced system settings', Performance: Settings, Advanced, Virtual memory: Change; untick 'Automatically manage', choose a drive with room, 'Custom size' with initial and maximum at least $([math]::Ceiling($neededGb - $ramGb) * 1024) MB, Set, then restart Windows"
if ($entries.Count -eq 0) {
    if (Test-PageEnough $ramGb) { Write-Ok "RAM $ramGb GB and no page file >= $neededGb GB" }
    else {
        Write-PageWarn $ramGb "$ramGb GB of RAM and no page file"
        $todo.Add("Set a page file of at least $([math]::Ceiling($neededGb - $ramGb)) GB")
    }
} elseif ($managed.Count -eq 0) {
    $maxGb = [math]::Round((($fixed | ForEach-Object { [double]$_[2] }) | Measure-Object -Sum).Sum / 1024, 1)
    $where = ($fixed | ForEach-Object { "$($_[0]) $([math]::Round([double]$_[1] / 1024, 1))-$([math]::Round([double]$_[2] / 1024, 1)) GB" }) -join ', '
    if (Test-PageEnough ($ramGb + $maxGb)) { Write-Ok "RAM $ramGb GB + fixed page file up to $maxGb GB ($where) >= $neededGb GB" }
    else {
        Write-PageWarn ($ramGb + $maxGb) "$ramGb GB of RAM and a page file of at most $maxGb GB ($where)"
        $todo.Add("Grow the page file to at least $([math]::Ceiling($neededGb - $ramGb)) GB")
    }
} else {
    $nowGb = [math]::Max(0, $limitGb - $ramGb)
    $free = 0; $cap = 0
    foreach ($e in $managed) {
        $drive = if ($e[0].StartsWith('?')) { $env:SystemDrive } else { $e[0].Substring(0, 2) }
        $gb = Get-DriveGb $drive
        if ($gb) { $free += $gb[0]; $cap += [math]::Min([math]::Max(3 * $ramGb, 4), $gb[1] / 8) }
    }
    $reach = [math]::Round($ramGb + [math]::Min($nowGb + $free, $cap), 1)
    if (Test-PageEnough $reach) { Write-Ok "RAM $ramGb GB + a page file Windows manages, which can grow to about $reach GB in all (now $limitGb GB); a fixed size is safer" }
    else {
        Write-PageWarn $reach "$ramGb GB of RAM and a page file that Windows manages and can grow to about $([math]::Round($reach - $ramGb, 1)) GB"
        $todo.Add("Set a fixed page file of at least $([math]::Ceiling($neededGb - $ramGb)) GB")
    }
}

# Hardware-accelerated GPU scheduling (Frame Generation needs it).
$hws = $null
try { $hws = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\GraphicsDrivers' -Name HwSchMode -ErrorAction Stop).HwSchMode } catch { }
if ($hws -eq 2) { Write-Ok 'hardware-accelerated GPU scheduling is on (HwSchMode=2)' }
else {
    Write-Warn "hardware-accelerated GPU scheduling is $(if ($null -eq $hws) { 'not set (off)' } else { "off (HwSchMode=$hws)" }); Frame Generation needs it."
    Write-Fix 'Settings, System, Display, Graphics, Change default graphics settings (Advanced graphics settings): Hardware-accelerated GPU scheduling On, then restart Windows'
    $todo.Add('Turn on hardware-accelerated GPU scheduling and restart')
}

# The NVIDIA driver (version 32.0.15.6094 reads as 560.94).
$nv = @(Get-CimInstance Win32_VideoController | Where-Object { $_.Name -match 'NVIDIA' })
if ($nv.Count -gt 0) {
    foreach ($g in $nv) {
        $digits = ($g.DriverVersion -replace '\.', '')
        $ver = if ($digits.Length -ge 5) { $d = $digits.Substring($digits.Length - 5); "$($d.Substring(0, 3)).$($d.Substring(3))" } else { $g.DriverVersion }
        Write-Ok "NVIDIA: $($g.Name), driver $ver"
        if ($g.Name -notmatch 'RTX') { Write-Warn 'not an RTX card: no DLSS. foxhound is tuned for RTX.' }
    }
    Write-Note 'NVIDIA shader cache size is not read here. Set it to Unlimited: NVIDIA Control Panel, Manage 3D settings, Shader Cache Size (the game makes about 88,000 pipelines).'
} else {
    Write-Warn "No NVIDIA card found ($((Get-CimInstance Win32_VideoController | ForEach-Object { $_.Name }) -join ', ')). foxhound is tuned for NVIDIA RTX; DLSS and Frame Generation need one."
    $todo.Add('An NVIDIA RTX card and driver (DLSS, Frame Generation)')
}

# Free space: the game drive (and whether it is an SSD), the cache drive, and C: for the driver's DXCache.
function Test-Space([string]$what, [string]$path, [double]$wantGb, [string]$fix) {
    $drive = ([IO.Path]::GetPathRoot([IO.Path]::GetFullPath($path))).TrimEnd('\')
    $gb = Get-DriveGb $drive
    if (-not $gb) { Write-Note "${what}: $drive cannot be read"; return }
    $media = Get-DriveMedia $drive
    $text = "${what}: $drive $($gb[0]) GB free of $($gb[1]) GB ($media)"
    if ($gb[0] -lt $wantGb) { Write-Warn "$text; wants about $wantGb GB free"; if ($fix) { Write-Fix $fix }; $todo.Add("Free space on $drive ($what)") }
    else { Write-Ok $text }
    return $media
}
if ($GameDir) {
    $media = Test-Space 'game drive' $GameDir 5 ''
    if ($media -eq 'HDD') {
        Write-Warn 'The game is on a hard disk: it streams while you play, and a hard disk means stutter in new areas.'
        Write-Fix 'move the game to an SSD; audio.rpf and movies.rpf (about 37 GB) may stay on the hard disk behind file links (mklink, admin)'
        $todo.Add('Move the game to an SSD')
    }
}
if (-not $CacheDir) {
    $CacheDir = Join-Path $env:LOCALAPPDATA 'victory\cache'
    $ini = Join-Path $env:LOCALAPPDATA 'foxhound\launcher.ini'
    if (Test-Path $ini) {
        $line = Select-String -LiteralPath $ini -Pattern '^cache_dir=(.+)$' | Select-Object -First 1
        if ($line) { $CacheDir = $line.Matches[0].Groups[1].Value.Replace('\\', '\') }
    }
}
$null = Test-Space 'cache drive' $CacheDir 10 "choose another Cache folder in the launcher, on an SSD with room"
$dxcache = Join-Path $env:LOCALAPPDATA 'NVIDIA\DXCache'
$dxItem = Get-Item -LiteralPath $dxcache -ErrorAction SilentlyContinue
if ($dxItem -and $dxItem.LinkType -eq 'Junction') {
    Write-Note "NVIDIA DXCache is a link to $($dxItem.Target)"
    $null = Test-Space 'DXCache drive' ([string]@($dxItem.Target)[0]) 15 ''
} else {
    $null = Test-Space 'system drive (NVIDIA DXCache grows about 11 GB)' $env:SystemDrive 15 "with the game and driver closed, from a non-admin cmd: rmdir /s /q `"%LOCALAPPDATA%\NVIDIA\DXCache`" && mkdir D:\NVIDIA\DXCache && mklink /J `"%LOCALAPPDATA%\NVIDIA\DXCache`" D:\NVIDIA\DXCache (D: being a drive with room)"
}

# ---------------------------------------------------------------------------------------------------------------
Write-Step '6. Finish'
if (Test-Path $launcherExe) {
    $desktop = [Environment]::GetFolderPath('Desktop')
    $lnk = Join-Path $desktop 'Foxhound.lnk'
    if (Test-Path $lnk) { Write-Ok "desktop shortcut: $lnk"; $skipped.Add('Shortcut: already on the desktop') }
    elseif ($dry) { Write-Would "make a desktop shortcut to $launcherExe" }
    elseif (Confirm-Step 'Make a desktop shortcut to Foxhound.exe?') {
        $shell = New-Object -ComObject WScript.Shell
        $s = $shell.CreateShortcut($lnk)
        $s.TargetPath = $launcherExe
        $s.WorkingDirectory = $package
        $s.Save()
        $done.Add("Desktop shortcut $lnk")
    } else { Write-Note 'no shortcut (the launcher offers one at its first start)' }

    $gameArgs = if ($GameDir) { "--game `"$GameDir`" --play" } else { '' }
    if ($Play -and -not $dry) {
        if (-not $GameDir) { Write-Warn '-Play without a game folder: starting the launcher, which asks for it.' }
        Start-Process -FilePath $launcherExe -WorkingDirectory $package -ArgumentList $gameArgs
        $done.Add('Started Foxhound.exe')
    } else {
        Write-Note "start it with: & `"$launcherExe`" $gameArgs"
    }
    Write-Note 'Press "Recommended settings" at the first start. The first launch translates shaders (2-5 minutes), and every scene stutters the first time it is shown; judge performance from the second launch.'
} else {
    Write-Note 'Foxhound.exe is not built yet (step 2).'
}

Write-Host ''
Write-Host '== Summary' -ForegroundColor Cyan
if ($dry) { Write-Host '   (check only: nothing was changed)' -ForegroundColor DarkGray }
Write-Host '   Done:' -ForegroundColor Green
if ($done.Count) { $done | ForEach-Object { Write-Host "     - $_" } } else { Write-Host '     (nothing)' }
Write-Host '   Already in place or skipped:'
if ($skipped.Count) { $skipped | ForEach-Object { Write-Host "     - $_" } } else { Write-Host '     (nothing)' }
Write-Host '   Needs you:' -ForegroundColor Yellow
if ($todo.Count) { $todo | ForEach-Object { Write-Host "     - $_" -ForegroundColor Yellow } } else { Write-Host '     (nothing)' }
if ($todo.Count -and -not $dry) { exit 1 }

# Throws files out of Windows' file cache without a restart and without admin rights, so that the next boot reads
# them from the drive as the first boot after a restart does (docs/splash.md "Reading ahead").
#
# How: each file is opened once for reading with FILE_FLAG_NO_BUFFERING and closed. NTFS keeps a file's cached
# pages coherent with such an open by writing back and dropping them, when no other open handle reads the file
# through the cache. Measured on a 512 MB file: 6,557 MB/s from the cache before, 145 MB/s (the hard disk) after.
# Nothing is written; the files' bytes and dates stay as they are.
#
#   .\scripts\cold-cache.ps1                    the files in every list VICTORY_PREFETCH=auto learned
#   .\scripts\cold-cache.ps1 -List <file>       the files of one list (<cache>\prefetch\boot-<title id>.txt)
#   .\scripts\cold-cache.ps1 -Files a.rpf,b.rpf the files named
#
# Run it with the game closed: a file the game holds open through the cache keeps its pages.
param(
    [string]$List,
    [string[]]$Files
)
$ErrorActionPreference = 'Stop'
if (Get-Process victory -ErrorAction SilentlyContinue) {
    throw 'victory.exe is running: close the game first (its open files keep their cached pages)'
}
if (-not $Files) {
    $lists = if ($List) { @($List) } else {
        $cache = if ($env:VICTORY_CACHE_DIR) { $env:VICTORY_CACHE_DIR } else { Join-Path $env:LOCALAPPDATA 'victory\cache' }
        @(Get-ChildItem (Join-Path $cache 'prefetch') -Filter 'boot-*.txt' -ErrorAction SilentlyContinue | ForEach-Object FullName)
    }
    if (-not $lists) { throw 'no learned list found: boot once with VICTORY_PREFETCH=auto, or name -Files' }
    # A list's lines after the first: size, first MiB, MiB, path, separated by tabs.
    $Files = @($lists | ForEach-Object { Get-Content $_ | Select-Object -Skip 1 } |
        Where-Object { $_ -and -not $_.StartsWith('#') } |
        ForEach-Object { ($_ -split "`t", 4)[3] } | Where-Object { $_ } | Select-Object -Unique)
}
$noBuffering = [IO.FileOptions]0x20000000
$done = 0
foreach ($file in $Files) {
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { Write-Warning "not found: $file"; continue }
    try {
        $stream = New-Object IO.FileStream -ArgumentList @([string]$file, [IO.FileMode]::Open, [IO.FileAccess]::Read,
            [IO.FileShare]::ReadWrite, [int]4096, $noBuffering)
        $stream.Close()
        $done++
    } catch {
        Write-Warning "could not open $file unbuffered: $($_.Exception.Message)"
    }
}
Write-Host "$done of $($Files.Count) files out of the file cache"

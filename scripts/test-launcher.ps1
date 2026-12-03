# Tests the launcher's decisions (launcher\Tests.cs: the page file check and its fix, on made-up PCs; LoadingPreview.cs:
# the loading screen's pictures and layout). Changes nothing on this PC and asks for no administrator rights.
#   .\scripts\test-launcher.ps1
#   .\scripts\test-launcher.ps1 -Render <folder>    also draws the checklist's windows, with made-up PCs, as .png files there
#   .\scripts\test-launcher.ps1 -ThisPc             also prints what the check reads on this PC and what the fix would propose
#   .\scripts\test-launcher.ps1 -Loading <folder>   also draws the loading screen's stages, with made-up progress and pictures, as .png files there
#   .\scripts\test-launcher.ps1 -ShowLoading        plays the loading screen through in a window, without the game or its tools
#                                                   (-Game <folder>: with that game folder's splash picture; -Own <file>: with that picture)
#   .\scripts\test-launcher.ps1 -LoadingCost        measures that window's processor time, over about a minute and a half
param([string]$Render, [switch]$ThisPc, [string]$Loading, [switch]$ShowLoading, [switch]$LoadingCost, [string]$Game, [string]$Own)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$csc = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
if (-not (Test-Path $csc)) { throw "No $csc (the .NET Framework 4 compiler)." }
$out = Join-Path $repo 'target\launcher'
New-Item -ItemType Directory -Force $out | Out-Null
$exe = Join-Path $out 'test-launcher.exe'
$sources = 'Launcher', 'Streamline', 'PageFile', 'CheckDialog', 'Loading', 'LoadingArt', 'Mark', 'Tests', 'LoadingPreview' | ForEach-Object { Join-Path $repo "launcher\$_.cs" }
& $csc -nologo -target:exe -platform:x64 -main:Foxhound.Tests "-out:$exe" -r:System.dll -r:System.Drawing.dll -r:System.Windows.Forms.dll -r:System.Xml.dll -r:System.IO.Compression.dll -r:System.IO.Compression.FileSystem.dll $sources
if ($LASTEXITCODE -ne 0) { throw 'the launcher tests did not compile' }
$arguments = @()
if ($Render) { New-Item -ItemType Directory -Force $Render | Out-Null; $arguments += '--render', (Resolve-Path $Render).Path }
if ($ThisPc) { $arguments += '--this-pc' }
if ($Game) { $arguments += '--game', $Game }
if ($Own) { $arguments += '--own', $Own }
if ($Loading) { New-Item -ItemType Directory -Force $Loading | Out-Null; $arguments += '--loading', (Resolve-Path $Loading).Path }
if ($ShowLoading) { $arguments += '--loading-show' }
if ($LoadingCost) { $arguments += '--loading-cost' }
& $exe @arguments
if ($LASTEXITCODE -ne 0) { throw 'a launcher test failed' }

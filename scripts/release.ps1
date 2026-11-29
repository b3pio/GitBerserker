# Makes a release: sets the version everywhere, then commits and tags it. Pushing the tag
# (git push --follow-tags) starts .github/workflows/release.yml, which builds the installer on GitHub and
# publishes the release; installed copies of GitBerserker then offer it as an update.
#
#   .\scripts\release.ps1                  next patch version (1.0.0 -> 1.0.1)
#   .\scripts\release.ps1 -Version 1.1.0
#   .\scripts\release.ps1 -Local           also build here and put the installer in the releases folder,
#                                          for testing updates from a folder
param(
    [string]$Version,
    [switch]$Local,
    [switch]$NoCommit
)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path

# Windows PowerShell turns a native program's stderr (cargo's and pnpm's progress) into errors, so
# native programs run with that switched off and are judged by their exit code.
function Invoke-Native([scriptblock]$Run, [switch]$AllowFailure) {
    $ErrorActionPreference = 'Continue'
    $out = & $Run 2>&1 | ForEach-Object { "$_" }
    if ($LASTEXITCODE -ne 0 -and -not $AllowFailure) {
        $out | Select-Object -Last 20 | ForEach-Object { Write-Host $_ }
        throw "Failed: $Run"
    }
    if ($LASTEXITCODE -eq 0) { $out }
}

function Read-Text($rel) { [IO.File]::ReadAllText((Join-Path $repo $rel)) }
function Write-Text($rel, $text) { [IO.File]::WriteAllText((Join-Path $repo $rel), $text) }

if ((Invoke-Native { git -C $repo status --porcelain }) -and -not $NoCommit) { throw 'Commit or stash your changes first; a release is made from a clean tree.' }

$conf = Read-Text 'src-tauri\tauri.conf.json'
$current = ([regex]'"version":\s*"([^"]+)"').Match($conf).Groups[1].Value
if (-not $Version) {
    $p = $current.Split('.')
    $Version = "$($p[0]).$($p[1]).$([int]$p[2] + 1)"
}
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "A version looks like 1.2.3, not $Version" }

$json = [regex]'"version":\s*"[^"]+"'
Write-Text 'src-tauri\tauri.conf.json' $json.Replace($conf, "`"version`": `"$Version`"", 1)
Write-Text 'package.json' $json.Replace((Read-Text 'package.json'), "`"version`": `"$Version`"", 1)
foreach ($toml in 'src-tauri\Cargo.toml', 'src-tauri\crates\berserker-core\Cargo.toml') {
    Write-Text $toml ([regex]'(?m)^version = "[^"]+"').Replace((Read-Text $toml), "version = `"$Version`"", 1)
}
# Cargo.lock carries the workspace's own versions.
$manifest = Join-Path $repo 'src-tauri\Cargo.toml'
Invoke-Native { cargo metadata --format-version 1 --manifest-path $manifest } | Out-Null
Write-Host "Version $current -> $Version"

if ($Local) {
    $common = (Invoke-Native { git -C $repo rev-parse --path-format=absolute --git-common-dir } | Select-Object -First 1).Trim()
    $out = Join-Path (Split-Path $common -Parent) 'releases'
    New-Item -ItemType Directory -Force $out | Out-Null
    $env:GITBERSERKER_UPDATE_SOURCE = $out
    Push-Location -LiteralPath $repo
    try {
        Invoke-Native { pnpm install --frozen-lockfile } | Out-Null
        Invoke-Native { pnpm tauri build } | Select-Object -Last 3 | ForEach-Object { Write-Host $_ }
    } finally { Pop-Location }
    $setup = Join-Path $repo "src-tauri\target\release\bundle\nsis\GitBerserker_${Version}_x64-setup.exe"
    Copy-Item -LiteralPath $setup -Destination $out -Force
    $last = Invoke-Native { git -C $repo describe --tags --abbrev=0 } -AllowFailure | Select-Object -First 1
    $notes = if ($last) { (Invoke-Native { git -C $repo log --no-merges --format='- %s' "$last..HEAD" }) -join "`n" } else { '' }
    $latest = [ordered]@{
        version   = $Version
        date      = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
        notes     = $notes
        installer = Split-Path $setup -Leaf
        sha256    = (Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash.ToLower()
    }
    [IO.File]::WriteAllText((Join-Path $out 'latest.json'), ($latest | ConvertTo-Json))
    # Three installers are plenty to go back to.
    Get-ChildItem -LiteralPath $out -Filter 'GitBerserker_*_x64-setup.exe' | Sort-Object LastWriteTime -Descending | Select-Object -Skip 3 | Remove-Item -Force
    Write-Host "Published $Version to $out"
}

if (-not $NoCommit) {
    Invoke-Native { git -C $repo add src-tauri/tauri.conf.json package.json src-tauri/Cargo.toml src-tauri/crates/berserker-core/Cargo.toml src-tauri/Cargo.lock } | Out-Null
    Invoke-Native { git -C $repo commit -q -m "Release $Version" } | Out-Null
    Invoke-Native { git -C $repo tag -a "v$Version" -m "GitBerserker $Version" } | Out-Null
    Write-Host "Tagged v$Version. Publish it with: git push --follow-tags"
}

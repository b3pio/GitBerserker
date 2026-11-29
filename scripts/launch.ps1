# Starts the release build with a scratch config folder and the DevTools port open, for smoke tests.
param(
    [string]$Repo,
    [string]$ConfigDir = (Join-Path $(if ($env:GB_SCRATCH) { $env:GB_SCRATCH } else { Join-Path ([IO.Path]::GetTempPath()) 'gitberserker-scratch' }) 'config'),
    [int]$Port = 9340
)
$ErrorActionPreference = 'Stop'
$exe = Join-Path $PSScriptRoot '..\src-tauri\target\release\GitBerserker.exe'
$exe = [IO.Path]::GetFullPath($exe)
[IO.Directory]::CreateDirectory($ConfigDir) | Out-Null
if ($Repo) {
    $settings = @{ openTabs = @($Repo); activeTab = $Repo; recentRepos = @($Repo) } | ConvertTo-Json
    [IO.File]::WriteAllText((Join-Path $ConfigDir 'settings.json'), $settings)
}
$psi = New-Object Diagnostics.ProcessStartInfo
$psi.FileName = $exe
$psi.UseShellExecute = $false
$psi.EnvironmentVariables['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS'] = "--remote-debugging-port=$Port"
$psi.EnvironmentVariables['GITBERSERKER_CONFIG_DIR'] = $ConfigDir
$p = [Diagnostics.Process]::Start($psi)
"started pid $($p.Id)"

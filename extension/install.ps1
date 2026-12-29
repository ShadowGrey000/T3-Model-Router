<#
.SYNOPSIS
  Builds the T3 Code extension for the installed T3 Code and starts its local bridge.
.DESCRIPTION
  scripts/install.ps1 calls this. Run it on its own from a source checkout while developing.
  Prints the folder that T3 Code loads through View > Use Custom Frontend.
.PARAMETER Root
  The router folder with bindings.local.json. Defaults to the repository.
.PARAMETER Cli
  Defaults to RouterCli.exe in the router folder. Source checkouts can build it with Cargo.
.PARAMETER Usage
  Add only the limits of all accounts in Thread Details. Needs no router app, only the extension folder in Root.
.PARAMETER Activate
  Select the new frontend in T3 Code's settings. T3 Code must be closed.
#>
[CmdletBinding()]
param([string]$Root, [string]$Cli, [switch]$Usage, [switch]$Activate)
$ErrorActionPreference = 'Stop'
if (!$Root) { $Root = Split-Path -Parent $PSScriptRoot }
$Root = (Resolve-Path -LiteralPath $Root).Path
# Empty when scripts/install.ps1 runs this as text.
$here = if ($PSScriptRoot) { $PSScriptRoot } else { Join-Path $Root 'extension' }
$node = (Get-Command node.exe).Source
$resources = Join-Path $env:LOCALAPPDATA 'Programs\t3code\resources'
$parent = Join-Path $env:LOCALAPPDATA 'T3 Model Router\Control Center'
$bundle = Join-Path $parent (Get-Date -Format 'yyyyMMdd-HHmmss-fff')
$t3 = if ($env:T3CODE_HOME) { $env:T3CODE_HOME } else { Join-Path $env:USERPROFILE '.t3' }
$settings = Join-Path $t3 'userdata\desktop-settings.json'

if (!$Usage -and !$Cli) {
    $Cli = Join-Path $Root 'RouterCli.exe'
    if (!(Test-Path -LiteralPath $Cli -PathType Leaf)) {
        $manifest = Join-Path $Root 'rust\Cargo.toml'
        if (!(Test-Path -LiteralPath $manifest -PathType Leaf)) {
            throw "RouterCli.exe is missing from $Root. Reinstall T3 Model Router or supply -Cli."
        }
        if (!(Get-Command cargo -ErrorAction SilentlyContinue)) {
            throw 'Building from source requires Cargo. Supply -Cli with a built RouterCli.exe or use the Windows release.'
        }
        & cargo build --locked --release --manifest-path $manifest --bin RouterCli
        if ($LASTEXITCODE) { throw 'Router CLI build failed' }
        $Cli = Join-Path $Root 'rust\target\release\RouterCli.exe'
    }
}
if (!$Usage) { $Cli = (Resolve-Path -LiteralPath $Cli).Path }
New-Item -ItemType Directory -Force $parent | Out-Null
$prepare = Join-Path $here 'prepare.cjs'
$frontend = if ($Usage) { & $node $prepare --usage $resources $bundle }
else { & $node $prepare $resources $bundle $Root (Join-Path $bundle 'RouterCli.exe') }
if ($LASTEXITCODE) {
    if (Test-Path -LiteralPath $bundle) { Remove-Item -LiteralPath $bundle -Recurse -Force }
    throw 'The extension could not be prepared for this T3 Code build'
}
if (!$Usage) { Copy-Item -LiteralPath $Cli -Destination (Join-Path $bundle 'RouterCli.exe') }

# Start the bridge at sign-in without a console window.
$bridge = Join-Path $bundle 'bridge.cjs'
$runner = Join-Path $bundle 'start.vbs'
Set-Content -LiteralPath $runner -Encoding Unicode -Value @"
Set shell = CreateObject("WScript.Shell")
shell.Run """$node"" ""$bridge""", 0, False
"@
$startup = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Startup'
New-Item -ItemType Directory -Force $startup | Out-Null
$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $startup 'T3 Model Router Control Center.lnk'))
$shortcut.TargetPath = Join-Path $env:SystemRoot 'System32\wscript.exe'
$shortcut.Arguments = '"' + $runner + '"'
$shortcut.WorkingDirectory = $bundle
$shortcut.Save()

if ($Activate) {
    if ($Usage) { & $node $prepare --select $settings $frontend }
    else { & $Cli --root $Root connect-t3 --frontend $frontend --json | Out-Null }
    if ($LASTEXITCODE) { throw 'T3 Code settings could not be updated' }
}
# Remove earlier bundles and their bridges. Keep the one T3 Code still uses until it is switched.
$live = ''
if (Test-Path -LiteralPath $settings) {
    $live = [string](Get-Content -LiteralPath $settings -Raw | ConvertFrom-Json).customFrontend.directory
}
$old = Get-ChildItem -LiteralPath $parent -Directory | Where-Object {
    $_.Name -match '^\d{8}-\d{6}-\d{3}$' -and $_.FullName -ne $bundle -and !$live.StartsWith($_.FullName + '\', 'OrdinalIgnoreCase')
}
foreach ($folder in $old) {
    Get-CimInstance Win32_Process -Filter "Name = 'node.exe'" |
        Where-Object { "$($_.CommandLine)".Contains($folder.FullName + '\bridge.cjs') } |
        ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue; Wait-Process -Id $_.ProcessId -Timeout 5 -ErrorAction SilentlyContinue }
    Remove-Item -LiteralPath $folder.FullName -Recurse -Force -ErrorAction SilentlyContinue
}
Start-Process -FilePath $node -ArgumentList ('"' + $bridge + '"') -WindowStyle Hidden
$ready = Join-Path $bundle 'bridge.pid'
for ($i = 0; $i -lt 50 -and !(Test-Path -LiteralPath $ready); $i++) { Start-Sleep -Milliseconds 100 }
if (!(Test-Path -LiteralPath $ready)) { throw "The bridge did not start from $bundle" }
Write-Output $frontend

<#
.SYNOPSIS
  Installs, updates and removes a packaged router inside a temporary Windows profile.
.DESCRIPTION
  Nothing outside the temporary folder changes. With -T3App, the T3 Code extension is
  installed too. It reads that T3 Code folder and never writes to it.
#>
param([Parameter(Mandatory)][string]$Package, [string]$T3App, [switch]$SkipThemeTest)
$ErrorActionPreference = 'Stop'
$box = Join-Path ([IO.Path]::GetTempPath()) ('router install ' + [guid]::NewGuid())
$local = "$box\Local"; $app = "$local\T3 Model Router"; $userdata = "$box\t3\userdata"
$keep = @{}
foreach ($name in 'LOCALAPPDATA', 'APPDATA', 'T3CODE_HOME', 'PSModulePath', 'T3_ROUTER_NO_PAUSE') { $keep[$name] = [Environment]::GetEnvironmentVariable($name) }
function Assert($ok, $what) { if (!$ok) { throw "Install test failed: $what" } }
function Read-Json($path) { Get-Content -LiteralPath $path -Raw | ConvertFrom-Json }
# The parameterized form runs as text while Windows blocks script files.
# `$typed` answers its questions.
function Invoke-Setup([string]$options, [string]$typed) {
    $shell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $command = "`$ErrorActionPreference = 'Stop'; if ((Get-ExecutionPolicy) -ne 'Restricted') { throw 'Script files are not blocked' }; " +
        "& ([scriptblock]::Create((Get-Content -LiteralPath '$PSScriptRoot\install.ps1' -Raw))) $options"
    $typed | & $shell -NoProfile -ExecutionPolicy Restricted -Command $command | Out-Host
    Assert ($LASTEXITCODE -eq 0) "setup $options"
}
# The public one-liner has different parameter binding from & ([scriptblock]::Create(...)).
# Exercise the exact pipeline twice in the same shell and cancel before any removal.
function Test-ExpressionSetup {
    $command = @'
$ErrorActionPreference = 'Stop'
$env:NO_COLOR = '1'
# Hosted PowerShell 7 can return EOF from Read-Host with redirected stdin.
# Supply only the menu answers here. Invoke-Setup also tests redirected input.
$answers = [System.Collections.Queue]::new()
foreach ($answer in '3','4','n','3','4','n') { $answers.Enqueue($answer) }
function Read-Host { $answers.Dequeue() }
$setup = Get-Content -LiteralPath './install.ps1' -Raw
try {
    $setup | Invoke-Expression
    $setup | Invoke-Expression
    if ($answers.Count) { throw 'Expected both removal menus' }
} catch { Write-Host $_.ScriptStackTrace; throw }
'@
    $shells = @("$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe")
    if ($seven = Get-Command pwsh.exe -ErrorAction SilentlyContinue) { $shells += $seven.Source }
    Push-Location $app
    try {
        foreach ($shell in $shells) {
            $output = & $shell -NoProfile -NonInteractive -Command $command
            $output | Out-Host
            Assert ($LASTEXITCODE -eq 0) "Invoke-Expression in $shell"
            Assert (@($output -match 'Cancelled. Nothing changed.').Count -eq 2) "repeat setup and cancel in $shell"
            Assert (Test-Path "$app\Router.exe") "router kept after cancellation in $shell"
        }
    } finally { Pop-Location }
}
# The double-click file, as started from PowerShell 7. It must survive replacing and removing itself.
function Invoke-Installed([string[]]$options) {
    $modules = $env:PSModulePath
    $env:PSModulePath = "$env:ProgramFiles\PowerShell\7\Modules"
    try { & "$app\Install-T3-Model-Router.cmd" @options | Out-Host } finally { $env:PSModulePath = $modules }
    Assert ($LASTEXITCODE -eq 0) "double-click setup $options"
}
New-Item -ItemType Directory -Path "$local\Programs", "$box\Roaming", $userdata -Force | Out-Null
try {
    $env:LOCALAPPDATA = $local; $env:APPDATA = "$box\Roaming"; $env:T3CODE_HOME = "$box\t3"; $env:T3_ROUTER_NO_PAUSE = '1'
    Set-Content "$userdata\settings.json" -Encoding ascii -Value '{"providerInstances":{"work":{"driver":"codex","displayName":"Work"},"spare":{"driver":"codex","displayName":"Spare"}},"mcpServers":{"other":{"enabled":true}}}'
    $options = @('-Package', $Package, '-Yes')
    if ($T3App) { New-Item -ItemType Junction -Path "$local\Programs\t3code" -Target $T3App | Out-Null } else { $options += '-SkipExtension' }

    Invoke-Setup ("-Package '$Package' -Yes" + $(if (!$T3App) { ' -SkipExtension' }))
    $settings = Read-Json "$userdata\settings.json"
    Assert ($settings.mcpServers.other.enabled) 'other MCP servers stay'
    Assert ($settings.mcpServers.'t3-model-router'.transport.command -eq "$app\RouterMcp.exe") 'MCP entry'
    Assert ("$((Read-Json "$app\bindings.local.json").AccountOrder)" -eq 'spare work') 'accounts from T3'
    Assert (Test-Path "$box\Roaming\Microsoft\Windows\Start Menu\Programs\T3 Model Router.lnk") 'Start menu entry'
    Assert (!(Test-Path "$userdata\themes")) 'no theme unless asked for'
    if ($T3App) {
        $folder = (Read-Json "$userdata\desktop-settings.json").customFrontend.directory
        Assert (Test-Path "$folder\router-composer.js") 'patched frontend'
        Assert (Test-Path "$folder\router-submission.mjs") 'submission hook installed'
        # T3 renames the file with the effort names between builds. The patched chat imports it.
        $chat = Get-Content -LiteralPath (Get-ChildItem -LiteralPath "$folder\assets" -Filter 'ChatView-*.js')[0].FullName -Raw
        Assert ($chat -match 'as routerEffortLabel\}\s*from\s*"\./([^"]+)"') 'effort names imported'
        & node.exe --check "$folder\assets\$($Matches[1])"
        Assert ($LASTEXITCODE -eq 0) "$($Matches[1]) syntax"
        foreach ($asset in 'ChatView', 'ProviderModelPicker', 'ReadOnlyThreadTimeline') {
            $files = @(Get-ChildItem -LiteralPath "$folder\assets" -Filter "$asset-*.js")
            Assert ($files.Count -eq 1) "one patched $asset"
            & node.exe --check $files[0].FullName
            Assert ($LASTEXITCODE -eq 0) "$asset syntax"
        }
        $bridge = Read-Json "$(Split-Path $folder)\bridge.json"
        Assert (!$bridge.missing) 'all frontend features fit'
        $answer = Invoke-RestMethod "http://127.0.0.1:$($bridge.port)/panel" -Method Post -ContentType 'application/json' -Headers @{ Authorization = "Bearer $($bridge.token)" } -Body '{"action":"status"}'
        Assert ($answer.mode.autoRoute -eq $false) 'bridge answers'
        $submit = Invoke-RestMethod "http://127.0.0.1:$($bridge.port)/submission" -Method Post -ContentType 'application/json' -Headers @{ Authorization = "Bearer $($bridge.token)" } -Body '{"action":"enabled"}'
        Assert ($submit.enabled -eq $false) 'submission reads Router switch'

        # A manual retry from the Windows package must work without the Rust toolchain.
        $retry = & "$app\extension\install.ps1" -Activate
        Assert ((Read-Json "$userdata\desktop-settings.json").customFrontend.directory -eq $retry) 'manual extension activation'
        Assert (Test-Path "$(Split-Path $retry)\RouterCli.exe") 'manual install uses packaged CLI'
    }

    # An update keeps the settings.
    & "$app\RouterCli.exe" --root $app mode --auto-route true --json | Out-Null
    if ($SkipThemeTest) { Invoke-Installed $options } else { Invoke-Installed ($options + '-Theme') }
    Assert ((Read-Json "$app\bindings.local.json").AutoRoute -eq $true) 'settings survive an update'
    if (!$SkipThemeTest) { Assert ((Read-Json "$userdata\themes\system24.json").name -eq 'system24') 'theme installed' }
    if ($T3App) {
        Assert (@(Get-ChildItem "$app\Control Center" -Directory).Count -eq 1) 'old extension removed'
        $folder = (Read-Json "$userdata\desktop-settings.json").customFrontend.directory
        $bridge = Read-Json "$(Split-Path $folder)\bridge.json"
        $submit = Invoke-RestMethod "http://127.0.0.1:$($bridge.port)/submission" -Method Post -ContentType 'application/json' -Headers @{ Authorization = "Bearer $($bridge.token)" } -Body '{"action":"enabled"}'
        Assert ($submit.enabled -eq $true) 'updated submission reads existing Router switch'
    }

    New-Item -ItemType Directory -Path "$app\missions\activity\v2\history" -Force | Out-Null
    Set-Content "$app\missions\activity\v2\history\sample.txt" 'saved'
    Set-Content "$app\mission.local.json" '{}'
    Set-Content "$app\outcomes.local.json" '{"version":1,"runs":[]}'
    Set-Content "$app\unrelated.local.json" '{}'
    Test-ExpressionSetup
    Invoke-Setup '' "3`n4`nn`n"
    Assert ((Test-Path "$app\Router.exe") -and (Test-Path "$app\mission.local.json")) 'cancel before any changes'
    Invoke-Installed '-Uninstall', '-Yes'
    $settings = Read-Json "$userdata\settings.json"
    Assert ($settings.mcpServers.other -and !$settings.mcpServers.'t3-model-router') 'MCP entry removed'
    Assert (!(Test-Path "$app\Router.exe") -and !(Test-Path "$app\Control Center")) 'programs removed'
    Assert (Test-Path "$app\bindings.local.json") 'settings kept'
    Assert (Test-Path "$app\missions\activity\v2\history\sample.txt") 'history kept by default'
    if ($T3App) { Assert (!(Read-Json "$userdata\desktop-settings.json").customFrontend) 'bundled frontend restored' }

    # A new T3 Code has saved no accounts yet.
    $saved = Get-Content "$userdata\settings.json" -Raw
    Move-Item "$app\bindings.local.json" "$box\bindings.json"
    Set-Content "$userdata\settings.json" -Encoding ascii -Value '{"defaultTheme":"dark"}'
    Invoke-Setup "-Package '$Package' -SkipExtension -Yes"
    Assert ((Read-Json "$userdata\settings.json").mcpServers.'t3-model-router') 'setup works without saved accounts'
    # A failure says why.
    Set-Content "$userdata\settings.json" -Encoding ascii -Value '{'
    $shell = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $told = & $shell -NoProfile -ExecutionPolicy Restricted -Command "try { & ([scriptblock]::Create((Get-Content -LiteralPath '$PSScriptRoot\install.ps1' -Raw))) -Package '$Package' -SkipExtension -Yes } catch { 'REASON: ' + `$_ }"
    Assert ("$told" -match 'REASON: RouterCli connect-t3 failed\. Invalid JSON in .*settings\.json') "the reason is shown: $($told | Select-Object -Last 3)"
    Set-Content "$userdata\settings.json" -Value $saved
    Move-Item "$box\bindings.json" "$app\bindings.local.json" -Force

    # The question: an unknown number asks again, and Enter takes the router.
    Invoke-Setup "-Package '$Package' -SkipExtension" "1`n9`n`n"
    Assert (Test-Path "$app\RouterCli.exe") 'Enter installs the router'
    Invoke-Setup "-Package '$Package' -SkipExtension" "2`n3`ny`n"
    Assert (!(Read-Json "$app\bindings.local.json").AutoRoute) 'clean install resets settings'
    Assert ((Test-Path "$app\missions\activity\v2\history\sample.txt") -and (Test-Path "$app\mission.local.json")) 'history only includes legacy plans'
    & "$app\RouterCli.exe" --root $app mode --auto-route true --json | Out-Null
    Invoke-Installed ($options + '-CleanInstall', '-Keep', 'Data')
    Assert ((Read-Json "$app\bindings.local.json").AutoRoute) 'clean install keeps data'
    Assert (!(Test-Path "$app\missions\activity\v2\history\sample.txt") -and !(Test-Path "$app\mission.local.json") -and !(Test-Path "$app\outcomes.local.json")) 'history reset'
    Invoke-Setup '-Remove -Keep None -Yes'
    Assert (!(Test-Path "$app\bindings.local.json") -and !(Test-Path "$app\routes.json") -and !(Test-Path "$app\missions")) 'remove both'
    Assert (Test-Path "$app\unrelated.local.json") 'unrelated files remain'
    if ($T3App) {
        # Account usage alone: no programs and no MCP server.
        Invoke-Setup "-Package '$Package'" "3`n"
        Assert (!(Test-Path "$app\RouterCli.exe")) 'usage needs no router'
        Assert (!(Read-Json "$userdata\settings.json").mcpServers.'t3-model-router') 'usage adds no MCP entry'
        $folder = (Read-Json "$userdata\desktop-settings.json").customFrontend.directory
        Assert (!(Test-Path "$folder\router-composer.js")) 'usage adds no router controls'
        $chat = @(Get-ChildItem -LiteralPath "$folder\assets" -Filter 'ChatView-*.js')
        Assert ((Get-Content -LiteralPath $chat[0].FullName -Raw).Contains('RouterUsage')) 'usage cards added'
        & node.exe --check $chat[0].FullName
        Assert ($LASTEXITCODE -eq 0) 'usage syntax'
        $config = Read-Json "$(Split-Path $folder)\bridge.json"
        Assert ($config.only -eq 'usage' -and !$config.missing) 'usage bridge'
        Assert (Get-Process -Id (Get-Content "$(Split-Path $folder)\bridge.pid")) 'usage bridge runs'

        # The extension replaces it, and is not replaced by it.
        Invoke-Setup "-Package '$Package' -Install router,usage -Yes"
        $folder = (Read-Json "$userdata\desktop-settings.json").customFrontend.directory
        Assert (Test-Path "$folder\router-composer.js") 'extension replaces usage'
        Invoke-Setup "-Package '$Package' -Install usage -Yes"
        Assert ((Read-Json "$userdata\desktop-settings.json").customFrontend.directory -eq $folder) 'extension stays'
        Invoke-Setup '-Uninstall -Yes'

        Invoke-Setup "-Package '$Package' -Install usage -Yes"
        Invoke-Setup '-Uninstall -Yes'
        Assert (!(Read-Json "$userdata\desktop-settings.json").customFrontend) 'usage removed'
        Assert (!(Test-Path "$app\Control Center")) 'usage files removed'
    }
    Write-Host 'Install, update and removal work'
} finally {
    foreach ($name in $keep.Keys) { [Environment]::SetEnvironmentVariable($name, $keep[$name]) }
    # Remove the link first, so clearing the folder cannot reach the real T3 Code.
    if (Test-Path -LiteralPath "$local\Programs\t3code") { [IO.Directory]::Delete("$local\Programs\t3code") }
    Remove-Item -LiteralPath $box -Recurse -Force -ErrorAction SilentlyContinue
}

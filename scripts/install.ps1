<#
.SYNOPSIS
  Installs T3 Model Router and connects it to T3 Code.
.DESCRIPTION
  Installs or updates the desktop app, CLI and MCP server, adds the accounts enabled in
  T3 Code, registers the MCP server, and installs the T3 Code extension.
  No administrator access is needed. Settings and history are kept when you update.

  irm https://github.com/ShadowGrey000/T3-Model-Router/releases/latest/download/install.ps1 | iex
.PARAMETER Directory
  Where to install. Defaults to %LOCALAPPDATA%\T3 Model Router.
.PARAMETER Version
  A release tag such as v1.6.0. Defaults to the latest release.
.PARAMETER Package
  Use a downloaded T3-Model-Router-Windows-x64.zip instead of downloading one.
.PARAMETER SkipExtension
  Install without the T3 Code extension.
.PARAMETER Theme
  Also install the system24 theme for T3 Code, without asking.
.PARAMETER Yes
  Answer yes to every question, but add the theme only with -Theme. Stops if T3 Code or the router is still open.
.PARAMETER Uninstall
  Remove the router, its MCP entry and the extension. Settings and history stay unless you agree to delete them.
#>
[CmdletBinding()]
param(
    [string]$Directory,
    [string]$Version = 'latest',
    [string]$Package,
    [switch]$SkipExtension,
    [switch]$Theme,
    [switch]$Yes,
    [switch]$Uninstall
)
# A child scope, so running this through iex leaves the caller's session as it was.
& {
    param($here)
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    $releases = 'https://github.com/ShadowGrey000/T3-Model-Router/releases'
    $themeSetup = 'https://raw.githubusercontent.com/ShadowGrey000/T3-Code-system24-Theme/main/install.ps1'
    $zipName = 'T3-Model-Router-Windows-x64.zip'
    $programs = 'Router.exe', 'RouterCli.exe', 'RouterMcp.exe', 'Preview.exe'
    $folders = 'schemas', 'extension', 'docs'
    $data = Join-Path $env:LOCALAPPDATA 'T3 Model Router'
    $bundles = Join-Path $data 'Control Center'
    $t3App = Join-Path $env:LOCALAPPDATA 'Programs\t3code'
    $t3Home = if ($env:T3CODE_HOME) { $env:T3CODE_HOME } else { Join-Path $env:USERPROFILE '.t3' }
    $startMenu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
    $appLink = Join-Path $startMenu 'T3 Model Router.lnk'
    $bridgeLink = Join-Path $startMenu 'Startup\T3 Model Router Control Center.lnk'
    if (!$Directory) { $Directory = $data }
    $Directory = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Directory).TrimEnd('\')

    function Write-Step($text) { Write-Host "  $text" }
    function Write-Note($text) { Write-Host "  $text" -ForegroundColor Yellow }
    function Confirm-Choice($question, $default) {
        if ($Yes) { return $true }
        $hint = if ($default) { '[Y/n]' } else { '[y/N]' }
        $answer = Read-Host "  $question $hint"
        if (!$answer.Trim()) { return $default }
        $answer.Trim() -match '^y'
    }
    function Get-Open {
        # Path is empty for processes of other users. Those are not ours.
        Get-Process | Where-Object {
            $_.Path -and ($_.Path.StartsWith("$t3App\", 'OrdinalIgnoreCase') -or
                ($_.Path.StartsWith("$Directory\", 'OrdinalIgnoreCase') -and $_.Path -notlike "$bundles\*"))
        }
    }
    function Wait-Closed {
        while ($open = @(Get-Open)) {
            $names = foreach ($path in ($open.Path | Sort-Object -Unique)) {
                if ($path.StartsWith("$t3App\", 'OrdinalIgnoreCase')) { 'T3 Code' } else { 'T3 Model Router' }
            }
            $names = ($names | Sort-Object -Unique) -join ' and '
            if ($Yes) { throw "Close $names, then run this again. T3 Code rewrites its settings while it is open." }
            Write-Note "Close $names first. Finish any running task, and exit the tray icons too."
            $null = Read-Host '  Press Enter when done, or Ctrl+C to stop'
        }
    }
    function Invoke-Router([string[]]$arguments) {
        $text = & (Join-Path $Directory 'RouterCli.exe') --root $Directory @arguments --json
        if ($LASTEXITCODE) { throw "RouterCli $($arguments[0]) failed" }
        $text | ConvertFrom-Json
    }
    function Stop-Bridge {
        Get-CimInstance Win32_Process -Filter "Name = 'node.exe'" |
            Where-Object { "$($_.CommandLine)".Contains("$bundles\") } |
            ForEach-Object {
                Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue
                Wait-Process -Id $_.ProcessId -Timeout 5 -ErrorAction SilentlyContinue
            }
    }
    function Find-Node {
        $node = Get-Command node.exe -ErrorAction SilentlyContinue
        if ($node) { return $node.Source }
        $usual = Join-Path $env:ProgramFiles 'nodejs\node.exe'
        if (Test-Path -LiteralPath $usual) { return $usual }
    }

    if (![Environment]::Is64BitOperatingSystem -or $env:OS -ne 'Windows_NT') { throw 'T3 Model Router needs 64-bit Windows.' }
    if (Test-Path -LiteralPath (Join-Path $Directory '.git')) { throw "$Directory is a source checkout. Choose another folder." }

    if ($Uninstall) {
        Write-Host 'Removing T3 Model Router'
        if (!(Test-Path -LiteralPath (Join-Path $Directory 'RouterCli.exe'))) { throw "T3 Model Router is not installed in $Directory" }
        Wait-Closed
        $null = Invoke-Router 'disconnect-t3'
        $null = Invoke-Router 'disconnect-t3', '--extension', $bundles
        Stop-Bridge
        foreach ($name in $programs + $folders + 'install.ps1', 'Install-T3-Model-Router.cmd') {
            $path = Join-Path $Directory $name
            if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Recurse -Force }
        }
        foreach ($path in $bundles, $appLink, $bridgeLink) {
            if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Recurse -Force }
        }
        # Never delete personal data without a typed yes, even with -Yes.
        if (!$Yes -and (Confirm-Choice 'Also delete your router settings and history?' $false)) {
            foreach ($name in 'missions', 'routes.json', '.router.lock', '.mission.lock') {
                $path = Join-Path $Directory $name
                if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Recurse -Force }
            }
            Get-ChildItem -LiteralPath $Directory -File -Filter '*.local.json' | Remove-Item -Force
        } else {
            Write-Step "Your settings and history are still in $Directory"
        }
        if ((Test-Path -LiteralPath $Directory) -and !(Get-ChildItem -LiteralPath $Directory -Force)) { Remove-Item -LiteralPath $Directory }
        Write-Host 'Done.' -ForegroundColor Green
        return
    }

    Write-Host ''
    Write-Host 'T3 Model Router setup' -ForegroundColor Green
    Wait-Closed

    $work = Join-Path ([IO.Path]::GetTempPath()) ('t3-model-router-' + [guid]::NewGuid())
    New-Item -ItemType Directory -Path $work | Out-Null
    try {
        # Missing or sample accounts mean a first install.
        $bindings = Join-Path $Directory 'bindings.local.json'
        $first = !(Test-Path -LiteralPath $bindings) -or (Get-Content -LiteralPath $bindings -Raw) -match 'codex_instance_id_from_t3'

        # 1. Find the files: beside this script, in a given ZIP, or in the release.
        #    An installed copy of this script fetches the release, so running it updates the router.
        $beside = $here -and (Test-Path -LiteralPath (Join-Path $here 'RouterCli.exe')) -and ($first -or $here -ne $Directory)
        if (!$Package -and $beside) {
            $source = $here
        } else {
            if (!$Package) {
                [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
                $from = if ($Version -eq 'latest') { "$releases/latest/download" } else { "$releases/download/$Version" }
                $Package = Join-Path $work $zipName
                Write-Step "Downloading $from/$zipName"
                Invoke-WebRequest -UseBasicParsing "$from/$zipName" -OutFile $Package
                Invoke-WebRequest -UseBasicParsing "$from/$zipName.sha256" -OutFile "$Package.sha256"
            }
            if (Test-Path -LiteralPath "$Package.sha256") {
                $expected = ((Get-Content -LiteralPath "$Package.sha256" -Raw).Trim() -split '\s+')[0]
                if ((Get-FileHash -LiteralPath $Package -Algorithm SHA256).Hash -ne $expected) { throw 'The download does not match its checksum. Try again.' }
                Write-Step 'Checksum verified'
            }
            $source = Join-Path $work 'files'
            Expand-Archive -LiteralPath $Package -DestinationPath $source
        }

        # 2. Install the app. Settings, routes and history stay as they are.
        New-Item -ItemType Directory -Path $Directory -Force | Out-Null
        if ($source -ne $Directory) {
            foreach ($name in $programs + 'install.ps1', 'Install-T3-Model-Router.cmd') {
                Copy-Item -LiteralPath (Join-Path $source $name) -Destination $Directory -Force
            }
            foreach ($name in $folders) {
                $target = Join-Path $Directory $name
                if (Test-Path -LiteralPath $target) { Remove-Item -LiteralPath $target -Recurse -Force }
                Copy-Item -LiteralPath (Join-Path $source $name) -Destination $target -Recurse
            }
            foreach ($name in 'bindings.local.json', 'routes.json') {
                if (!(Test-Path -LiteralPath (Join-Path $Directory $name))) {
                    Copy-Item -LiteralPath (Join-Path $source $name) -Destination $Directory
                }
            }
        }
        New-Item -ItemType Directory -Path $startMenu -Force | Out-Null
        $link = (New-Object -ComObject WScript.Shell).CreateShortcut($appLink)
        $link.TargetPath = Join-Path $Directory 'Router.exe'
        $link.WorkingDirectory = $Directory
        $link.Save()
        Write-Step "App installed in $Directory"

        # 3. Accounts and MCP server.
        $connect = @('connect-t3')
        if ($first) { $connect += '--import-accounts' }
        $t3 = Test-Path -LiteralPath (Join-Path $t3Home 'userdata')
        if ($t3) {
            $done = Invoke-Router $connect
            if ($done.accounts) { Write-Step "Accounts added: $($done.accounts -join ', ')" }
            if ($done.needModel) { Write-Note "Add these in the app, Accounts page. They need a model ID: $($done.needModel -join ', ')" }
            if ($done.replaced) { Write-Note "The MCP entry pointed to $($done.replaced) before." }
            Write-Step 'MCP server registered in T3 Code'
        } else {
            Write-Note 'T3 Code has not been set up for this Windows user. Install and open it once, then run this again.'
        }

        # 4. Extension.
        $extension = $false
        if ($t3 -and !$SkipExtension) {
            $node = Find-Node
            if (!$node -and (Get-Command winget.exe -ErrorAction SilentlyContinue) -and
                (Confirm-Choice 'The extension needs Node.js. Install it with winget?' $true)) {
                & winget.exe install --id OpenJS.NodeJS.LTS --exact --accept-source-agreements --accept-package-agreements | Out-Host
                $node = Find-Node
            }
            $resources = Join-Path $t3App 'resources'
            if (!$node) {
                Write-Note 'Extension skipped. Install Node.js from https://nodejs.org, then run this again.'
            } elseif (!(Test-Path -LiteralPath (Join-Path $resources 'app.asar'))) {
                Write-Note "Extension skipped. T3 Code was not found in $t3App."
            } else {
                $env:PATH = (Split-Path $node) + ';' + $env:PATH
                & $node (Join-Path $Directory 'extension\prepare.cjs') --check $resources
                if ($LASTEXITCODE) {
                    Write-Note 'Extension skipped. Check for a router release matching your T3 Code build. Routing in chat still works through the MCP server.'
                } elseif (Confirm-Choice 'Use the extension? T3 Code will load a patched copy of its interface from this PC.' $true) {
                    try {
                        # Run its text, not the file. Windows blocks script files by default, but not this.
                        $setup = [scriptblock]::Create((Get-Content -LiteralPath (Join-Path $Directory 'extension\install.ps1') -Raw))
                        $folder = & $setup -Root $Directory -Cli (Join-Path $Directory 'RouterCli.exe') -Activate
                        $extension = $true
                        Write-Step "Extension installed in $folder"
                    } catch {
                        Write-Note "Extension not installed. $($_.Exception.Message)"
                    }
                }
            }
        }

        # 5. Theme. It has its own repository and installer, which asks for the accent color.
        #    Someone who already has it is not asked again.
        $hasTheme = Test-Path -LiteralPath (Join-Path $t3Home 'userdata\themes\system24.json')
        if ($t3 -and ($Theme -or (!$Yes -and !$hasTheme -and
            (Confirm-Choice 'Also install the system24 theme? It gives all of T3 Code a terminal look, with an accent color you choose.' $false)))) {
            try {
                [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
                & ([scriptblock]::Create((Invoke-RestMethod -UseBasicParsing $themeSetup))) -Yes:$Yes
            } catch {
                Write-Note "Theme not installed. $($_.Exception.Message)"
            }
        }

        # 6. Check the result.
        $mode = Invoke-Router 'mode'
        $reply = '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' | & (Join-Path $Directory 'RouterMcp.exe') --root $Directory | ConvertFrom-Json
        if ($LASTEXITCODE -or !$reply.result.tools) { throw 'The MCP server did not answer' }
        Write-Step "Router and MCP server answer. $(@($reply.result.tools).Count) tools available"

        Write-Host ''
        if ($extension) {
            Write-Host 'Router and extension ready.' -ForegroundColor Green
        } else {
            Write-Note 'Router ready. This run did not install the T3 Code extension.'
        }
        $next = @('Open T3 Code.')
        if ($extension) {
            $next += 'Turn on the Router switch beside the paperclip to route new requests.'
        } elseif (!$mode.autoRoute) {
            $next += 'Open T3 Model Router from the Start menu and turn on Automatic routing in General.'
        }
        $next += 'Accounts, models and rules are in the app: Start menu, T3 Model Router.'
        for ($i = 0; $i -lt $next.Count; $i++) { Write-Host "  $($i + 1). $($next[$i])" }
        Write-Host ''
    } finally {
        Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
    }
} $PSScriptRoot

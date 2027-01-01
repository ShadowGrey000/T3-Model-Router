<#
.SYNOPSIS
  Installs T3 Model Router, the T3 Code system24 theme and the account usage cards, or the ones you choose.
.DESCRIPTION
  Asks which of the three you want.
  1. T3 Model Router: the desktop app, CLI, MCP server and T3 Code extension.
  2. T3 Code system24: a theme for T3 Code. Its own installer asks for the look and accent color.
  3. Account usage: the limits of all accounts in Thread Details. The extension of 1 includes it.
  No administrator access is needed. Settings and history are kept when you update.

  irm https://github.com/ShadowGrey000/T3-Model-Router/releases/latest/download/install.ps1 | iex
.PARAMETER Install
  What to install, without the question: router, theme and usage, or 1, 2 and 3. Separate several with commas.
.PARAMETER Directory
  Where to install. Defaults to %LOCALAPPDATA%\T3 Model Router.
.PARAMETER Version
  A release tag such as v1.6.0. Defaults to the latest release.
.PARAMETER Package
  Use a downloaded T3-Model-Router-Windows-x64.zip instead of downloading one.
.PARAMETER SkipExtension
  Install without the T3 Code extension.
.PARAMETER Theme
  Same as -Install router,theme.
.PARAMETER Yes
  Answer yes to every question. Installs the router unless you use -Install or -Theme. Stops if T3 Code or the router is still open.
.PARAMETER Uninstall
  Also -Remove. Remove the router, its MCP entry, the extension and the usage cards.
.PARAMETER CleanInstall
  Verify a fresh package, remove the old installation, then install again.
.PARAMETER Keep
  For removal or clean install, keep All, Data (settings), History, or None.
  Without this option, ask first. With -Yes alone, keep both.
#>
[CmdletBinding()]
param(
    [string[]]$Install,
    [string]$Directory,
    [string]$Version = 'latest',
    [string]$Package,
    [switch]$SkipExtension,
    [switch]$Theme,
    [switch]$Yes,
    [Alias('Remove')][switch]$Uninstall,
    [Alias('Clean')][switch]$CleanInstall,
    [string]$Keep
)
# A child scope, so running this through iex leaves the caller's session as it was.
& {
    param($here)
    $ErrorActionPreference = 'Stop'
    # Invoke-Expression applies ValidateSet to the empty value of an omitted
    # string parameter. Validate explicit choices here so omission opens the menu.
    $keepOptions = 'All','Data','History','None'
    if ($Keep -and $Keep -notin $keepOptions) { throw 'Use -Keep All, Data, History or None.' }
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

    $parts = [ordered]@{
        router = 'T3 Model Router', 'Picks the account, model and effort of your requests. App, MCP server and T3 Code extension', 'App, MCP server and T3 Code extension'
        theme = 'T3 Code system24', 'A terminal look for all of T3 Code: system24 or SHADOW, with an accent color you choose', 'A terminal look for all of T3 Code'
        usage = 'Account usage', 'The limits of all your accounts in Thread Details. The extension of 1 includes it', 'All account limits. The router includes it'
    }

    # The logo, colors and arrow-key menu need a real console. Anything else, and -Yes, gets plain lines.
    $fancy = !$Yes -and !$env:NO_COLOR -and $Host.Name -eq 'ConsoleHost' -and $Host.UI.SupportsVirtualTerminal -and
        ![Console]::IsInputRedirected -and ![Console]::IsOutputRedirected -and [Console]::WindowWidth -ge 60
    # This file stays ASCII: Windows PowerShell misreads other characters in a script without a BOM.
    # The glyphs are ones Consolas has, for the classic console window.
    $esc = [string][char]27
    $dot = [char]0x25CF; $ring = [char]0x25CB; $arrow = [char]0x25BA
    $down = [char]0x2502; $across = [char]0x2500; $fork = [char]0x251C; $split = [char]0x252C; $corner = [char]0x2514
    $full = [string][char]0x2588; $empty = [string][char]0x2591
    $ui = @{ open = $false }

    function Format-Color($text, $color) {
        $code = switch ($color) {
            'green' { '38;2;63;207;170' }
            'dim' { '38;2;123;135;131' }
            'yellow' { '38;2;235;190;110' }
            'blue' { '38;2;143;183;255' }
            'orange' { '38;2;232;162;124' }
            'bold' { '1' }
            'selected' { '48;2;23;71;59;38;2;223;251;242' }
        }
        "$esc[${code}m$text$esc[0m"
    }
    # An open line is one in progress. The next line replaces it.
    function Write-Line($text, [switch]$Open) {
        $start = if ($ui.open) { "`r$esc[K" } else { '' }
        $ui.open = [bool]$Open
        Write-Host "$start$text" -NoNewline:$Open
    }
    function Write-Gap { if (!$ui.open) { Write-Line "  $(Format-Color $down green)" } }
    function Split-Text([string]$text, [int]$width) {
        $line = ''
        foreach ($word in $text -split ' ') {
            if ($line -and $line.Length + 1 + $word.Length -gt $width) { $line; $line = $word }
            elseif ($line) { $line += " $word" }
            else { $line = $word }
        }
        $line
    }
    function Write-Title($text) {
        Write-Host ''
        if (!$fancy) { Write-Host $text -ForegroundColor Green; return }
        if ([Console]::WindowWidth -ge 76) {
            $shades = '122;240;208', '95;224;189', '70;203;169', '48;181;148', '38;154;126', '29;127;104'
            $logo = @(
                '########7######7     ######7  ######7 ##7   ##7########7#######7######7 '
                'L==##F==JL====##7    ##F==##7##F===##7##|   ##|L==##F==J##F====J##F==##7'
                '   ##|    #####FJ    ######FJ##|   ##|##|   ##|   ##|   #####7  ######FJ'
                '   ##|    L===##7    ##F==##7##|   ##|##|   ##|   ##|   ##F==J  ##F==##7'
                '   ##|   ######FJ    ##|  ##|L######FJL######FJ   ##|   #######7##|  ##|'
                '   L=J   L=====J     L=J  L=J L=====J  L=====J    L=J   L======JL=J  L=J'
            )
            for ($i = 0; $i -lt $logo.Count; $i++) {
                $row = $logo[$i].Replace('#', $full).Replace('=', [string][char]0x2550).Replace('|', [string][char]0x2551)
                $row = $row.Replace('F', [string][char]0x2554).Replace('7', [string][char]0x2557).Replace('L', [string][char]0x255A).Replace('J', [string][char]0x255D)
                Write-Host "  $esc[38;2;$($shades[$i])m$row$esc[0m"
            }
            Write-Host ''
        }
        Write-Line "  $(Format-Color $dot green)  $(Format-Color $text bold)"
    }
    # A stop on the route. Several details branch off.
    function Write-Step($label, [string[]]$details) {
        if (!$fancy) {
            Write-Host $(if ($details) { "  ${label}: $($details -join ', ')" } else { "  $label" })
            return
        }
        Write-Gap
        if ($details.Count -gt 1) {
            $colors = 'blue', 'orange', 'green', 'yellow'
            for ($i = 0; $i -lt $details.Count; $i++) {
                $lead = if (!$i) { "$fork$across$split" } elseif ($i -eq $details.Count - 1) { "$down $corner" } else { "$down $fork" }
                $name = if ($i) { '' } else { $label }
                Write-Line "  $(Format-Color "$lead$across$dot" green)  $($name.PadRight(14))$(Format-Color $details[$i] $colors[$i % 4])"
            }
            return
        }
        # The download bar is colored already and fits.
        $lines = @(if ("$details".Contains($esc)) { "$details" } else { Split-Text "$details" ([Console]::WindowWidth - 24) })
        Write-Line "  $(Format-Color "$fork$across$dot" green)  $($label.PadRight(16))$(Format-Color $lines[0] dim)"
        foreach ($line in $lines | Select-Object -Skip 1) { Write-Line "  $(Format-Color $down green)$(' ' * 20)$(Format-Color $line dim)" }
    }
    function Start-Step($label, $detail) {
        if (!$fancy) { return }
        Write-Gap
        Write-Line "  $(Format-Color "$fork$across" green)$(Format-Color $ring dim)  $($label.PadRight(16))$(Format-Color $detail dim)" -Open
    }
    function Write-Note($text) {
        if (!$fancy) { Write-Host "  $text" -ForegroundColor Yellow; return }
        Write-Gap
        $mark = Format-Color '!' yellow
        foreach ($line in Split-Text $text ([Console]::WindowWidth - 9)) {
            Write-Line "  $(Format-Color $down green) $mark  $(Format-Color $line yellow)"
            $mark = ' '
        }
    }
    function Write-End($text, [string[]]$next, [switch]$Partial) {
        if ($fancy) {
            Write-Gap
            Write-Line "  $(Format-Color "$corner$across$arrow" green)  $(Format-Color $text $(if ($Partial) { 'yellow' } else { 'green' }))"
        } else {
            Write-Host "  $text" -ForegroundColor $(if ($Partial) { 'Yellow' } else { 'Green' })
        }
        for ($i = 0; $i -lt $next.Count; $i++) {
            if (!$fancy) { Write-Host "  $($i + 1). $($next[$i])"; continue }
            $lead = "$($i + 1)."
            foreach ($line in Split-Text $next[$i] ([Console]::WindowWidth - 12)) { Write-Host "       $lead $line"; $lead = '  ' }
        }
        Write-Host ''
    }
    function Read-Answer($question) {
        if (!$fancy) {
            $answer = Read-Host "  $question"
            if ($null -eq $answer) { throw 'Setup needs interactive input. Run in a terminal or use -Yes.' }
            return $answer
        }
        Write-Gap
        $lines = @(Split-Text $question ([Console]::WindowWidth - 16))
        for ($i = 0; $i -lt $lines.Count; $i++) {
            $text = "  $(Format-Color $down green) $(Format-Color $(if ($i) { ' ' } else { '?' }) green)  $($lines[$i])"
            if ($i -lt $lines.Count - 1) { Write-Line $text } else { Write-Host "$text " -NoNewline }
        }
        Read-Host
    }
    function Save-Download($url, $file) {
        if (!$fancy) {
            Write-Step 'Downloading' $url
            Invoke-WebRequest -UseBasicParsing $url -OutFile $file
            return
        }
        Start-Step 'Download' 'connecting'
        $response = [Net.WebRequest]::Create($url).GetResponse()
        try {
            $total = $response.ContentLength
            $in = $response.GetResponseStream()
            $out = [IO.File]::Create($file)
            try {
                $buffer = New-Object byte[] 65536
                $got = 0
                $clock = [Diagnostics.Stopwatch]::StartNew()
                $shown = -100
                do {
                    $read = $in.Read($buffer, 0, $buffer.Length)
                    $out.Write($buffer, 0, $read)
                    $got += $read
                    if (!$read -or $clock.ElapsedMilliseconds - $shown -ge 80) {
                        $shown = $clock.ElapsedMilliseconds
                        $size = '{0:N1} MB' -f ($got / 1MB)
                        if ($total -gt 0) {
                            $cells = [int][Math]::Floor(20 * $got / $total)
                            $size = "$(Format-Color ($full * $cells) green)$(Format-Color ($empty * (20 - $cells)) dim) $('{0,3}' -f [int][Math]::Floor(100 * $got / $total))%  $size"
                        }
                        Start-Step 'Download' $size
                    }
                } while ($read)
                if ($total -gt 0 -and $got -ne $total) { throw 'The download stopped early. Try again.' }
            } finally { $out.Dispose() }
        } finally { $response.Dispose() }
        Write-Step 'Download' $size
    }
    function Confirm-Choice($question, $default) {
        if ($Yes) { return $true }
        $hint = if ($default) { '[Y/n]' } else { '[y/N]' }
        $answer = Read-Answer "$question $hint"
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
            $null = Read-Answer 'Press Enter when done, or Ctrl+C to stop'
        }
    }
    # Accepts names and numbers. Returns nothing when one of them is unknown.
    function Resolve-Parts([string]$text) {
        $names = @($parts.Keys)
        $found = foreach ($word in $text.ToLowerInvariant() -split '[\s,+]+' -ne '') {
            if ($word -match '^[1-3]$') { $names[[int]$word - 1] } elseif ($names -contains $word) { $word } else { return }
        }
        $names | Where-Object { $found -contains $_ }
    }
    # The same question with arrow keys.
    function Select-Parts([string[]]$default) {
        $names = @($parts.Keys)
        $picked = @{}
        foreach ($name in $default) { $picked[$name] = $true }
        $at = [Math]::Max(0, [array]::IndexOf($names, $default[0]))
        $help = "$([char]0x2191)$([char]0x2193) move, Space select, Enter install"
        $hint = $help
        $done = $false
        Write-Gap
        Write-Line "  $(Format-Color $dot green)  $(Format-Color 'What do you want to install?' bold)"
        Write-Line "  $(Format-Color $down green)  $(Format-Color 'Previews: https://github.com/ShadowGrey000/T3-Model-Router' dim)"
        Write-Gap
        [Console]::CursorVisible = $false
        try {
            while ($true) {
                for ($i = 0; $i -lt $names.Count; $i++) {
                    $on = $picked[$names[$i]]
                    $here = $i -eq $at -and !$done
                    $title = $parts[$names[$i]][0].PadRight(20)
                    $about = $parts[$names[$i]][2]
                    $room = [Console]::WindowWidth - 33
                    if ($about.Length -gt $room) { $about = $about.Substring(0, $room - 3) + '...' }
                    $row = if ($here) {
                        Format-Color "$arrow $(if ($on) { $dot } else { $ring }) $title $($about.PadRight([Math]::Min(48, $room)))" selected
                    } elseif ($on) {
                        "  $(Format-Color $dot green) $title $(Format-Color $about dim)"
                    } else {
                        Format-Color "  $ring $title $about" dim
                    }
                    Write-Host "`$esc[K  $(Format-Color $down green)  $row"
                }
                if ($done) { Write-Host "$esc[K" -NoNewline; break }
                Write-Host "`$esc[K  $(Format-Color $down green)  $(Format-Color $hint dim)" -NoNewline
                $hint = $help
                # A blocking read would ignore Ctrl+C until the next key.
                while (![Console]::KeyAvailable) { Start-Sleep -Milliseconds 20 }
                $key = [Console]::ReadKey($true)
                switch ($key.Key) {
                    'UpArrow' { $at = ($at + $names.Count - 1) % $names.Count }
                    'DownArrow' { $at = ($at + 1) % $names.Count }
                    'Spacebar' { $picked[$names[$at]] = !$picked[$names[$at]] }
                    'Enter' {
                        if ($names | Where-Object { $picked[$_] }) { $done = $true }
                        else { $hint = 'Select at least one with Space' }
                    }
                    default {
                        if ("$($key.KeyChar)" -match '^[1-3]$') {
                            $at = [int]"$($key.KeyChar)" - 1
                            $picked[$names[$at]] = !$picked[$names[$at]]
                        }
                    }
                }
                Write-Host "`$esc[$($names.Count)A" -NoNewline
            }
        } finally { [Console]::CursorVisible = $true }
        $names | Where-Object { $picked[$_] }
    }
    function Read-Parts([string[]]$default) {
        if ($fancy) { return Select-Parts $default }
        $numbers = foreach ($name in $default) { @($parts.Keys).IndexOf($name) + 1 }
        $i = 0
        foreach ($part in $parts.Values) {
            $i++
            Write-Host "  $i  $($part[0])" -ForegroundColor Cyan
            Write-Host "     $($part[1])"
        }
        Write-Host '  Previews: https://github.com/ShadowGrey000/T3-Model-Router#choose-what-to-install'
        while ($true) {
            $answer = Read-Host "  What do you want to install? One or more numbers, such as 1,2. Enter for $($numbers -join ',')"
            if (!$answer.Trim()) { return $default }
            $chosen = @(Resolve-Parts $answer)
            if ($chosen) { return $chosen }
            Write-Note "'$answer' is not a choice. Enter 1, 2 or 3, or several, such as 1,2."
        }
    }
    # What T3 Code loads from here now: 'full', 'usage' for only the usage cards, or nothing.
    function Get-Extension {
        $file = Join-Path $t3Home 'userdata\desktop-settings.json'
        if (!(Test-Path -LiteralPath $file)) { return }
        $folder = [string](Get-Content -LiteralPath $file -Raw | ConvertFrom-Json).customFrontend.directory
        if (!$folder.StartsWith("$bundles\", 'OrdinalIgnoreCase')) { return }
        $config = Join-Path (Split-Path $folder) 'bridge.json'
        if (!(Test-Path -LiteralPath $config)) { return }
        if ((Get-Content -LiteralPath $config -Raw | ConvertFrom-Json).only) { 'usage' } else { 'full' }
    }
    function Invoke-Router([string[]]$arguments) {
        # With Stop, Windows PowerShell would end at the first error line and hide the rest.
        $ErrorActionPreference = 'Continue'
        $text = @(& (Join-Path $Directory 'RouterCli.exe') --root $Directory @arguments --json 2>&1)
        $code = $LASTEXITCODE
        $ErrorActionPreference = 'Stop'
        $problem = @($text | Where-Object { $_ -is [Management.Automation.ErrorRecord] } | ForEach-Object { "$_".Trim() }) -join ' '
        if ($code) { throw "RouterCli $($arguments[0]) failed. $(if ($problem) { $problem } else { "Exit code $code" })" }
        $text | Where-Object { $_ -isnot [Management.Automation.ErrorRecord] } | ConvertFrom-Json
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
    # Returns the T3 Code resources and puts Node.js on the PATH, or explains why the T3 Code window cannot be changed.
    function Get-Resources($name) {
        $node = Find-Node
        if (!$node -and (Get-Command winget.exe -ErrorAction SilentlyContinue) -and
            (Confirm-Choice "$name needs Node.js. Install it with winget?" $true)) {
            & winget.exe install --id OpenJS.NodeJS.LTS --exact --accept-source-agreements --accept-package-agreements | Out-Host
            $node = Find-Node
        }
        $resources = Join-Path $t3App 'resources'
        if (!$node) {
            Write-Note "$name skipped. Install Node.js from https://nodejs.org, then run this again."
        } elseif (!(Test-Path -LiteralPath (Join-Path $resources 'app.asar'))) {
            Write-Note "$name skipped. T3 Code was not found in $t3App."
        } else {
            $env:PATH = (Split-Path $node) + ';' + $env:PATH
            $resources
        }
    }
    # Runs the text of the extension's script, not the file. Windows blocks script files by default, but not this.
    function Install-Extension($from, $options) {
        $setup = [scriptblock]::Create((Get-Content -LiteralPath (Join-Path $from 'extension\install.ps1') -Raw))
        & $setup -Root $from -Activate @options
    }

    if (![Environment]::Is64BitOperatingSystem -or $env:OS -ne 'Windows_NT') { throw 'T3 Model Router needs 64-bit Windows.' }
    if (Test-Path -LiteralPath (Join-Path $Directory '.git')) { throw "$Directory is a source checkout. Choose another folder." }

    $installed = Test-Path -LiteralPath (Join-Path $Directory 'RouterCli.exe') -PathType Leaf
    $usageOnly = !$installed -and (Get-Extension) -eq 'usage'
    $personal = 'bindings.local.json', 'routes.json', 'availability.local.json', 'app.local.json', 'settings-backups'
    $history = 'missions', 'mission.local.json', 'outcomes.local.json'
    $saved = @($personal + $history | Where-Object { Test-Path -LiteralPath (Join-Path $Directory $_) })
    # A custom folder may have unrelated files with names like routes.json.
    $receipt = Join-Path $Directory '.t3-router-data'
    $owned = $installed -or $Directory -eq $data -or (Test-Path -LiteralPath $receipt -PathType Leaf)
    if ($Uninstall -and ($CleanInstall -or $Install -or $Theme)) { throw 'Choose either removal or installation.' }
    if ($Keep -and !$Uninstall -and !$CleanInstall) { throw 'Use -Keep with -Remove or -CleanInstall.' }
    Write-Title 'T3 Model Router setup'
    if (!$Yes -and !$Install -and !$Theme -and !$CleanInstall -and !$Uninstall -and ($installed -or $usageOnly -or $saved)) {
        do {
            $action = (Read-Answer '1 Install or update [Enter]   2 Clean install   3 Remove   Q Quit').Trim()
        } until ($action -match '^[123q]?$')
        if ($action -eq 'q') { return }
        $CleanInstall = $action -eq '2'
        $Uninstall = $action -eq '3'
    }

    function Remove-Router {
        if ($installed) {
            $null = Invoke-Router 'disconnect-t3'
            $null = Invoke-Router 'disconnect-t3', '--extension', $bundles
        } elseif ($usageOnly) {
            # Without Node.js the setting stays. T3 Code uses its own interface when the folder is gone.
            if ($node = Find-Node) {
                $prepare = Get-ChildItem -Path "$bundles\*\prepare.cjs" | Select-Object -Last 1
                & $node $prepare.FullName --deselect (Join-Path $t3Home 'userdata\desktop-settings.json') $bundles
            }
        }
        if ($installed -or $usageOnly) {
            Stop-Bridge
            foreach ($path in $bundles, $bridgeLink) {
                if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Recurse -Force }
            }
        }
        $remove = @()
        if ($installed) {
            $remove += $programs + $folders + 'install.ps1', 'Install-T3-Model-Router.cmd'
            if (Test-Path -LiteralPath $appLink) { Remove-Item -LiteralPath $appLink -Force }
            # The app's own Start with Windows entry, unless it starts another copy.
            $run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
            $starts = (Get-ItemProperty -LiteralPath $run -Name 'T3 Model Router' -ErrorAction SilentlyContinue).'T3 Model Router'
            if ($Uninstall -and $starts -and $starts.StartsWith("`"$(Join-Path $Directory 'Router.exe')`"", 'OrdinalIgnoreCase')) {
                Remove-ItemProperty -LiteralPath $run -Name 'T3 Model Router'
            }
        }
        if ($owned) {
            $remove += '.router.lock', '.mission.lock'
            if ($Keep -in 'None','History') { $remove += $personal }
            if ($Keep -in 'None','Data') { $remove += $history }
            if ($Keep -eq 'None') { $remove += '.t3-router-data' }
            elseif ($installed -and $Directory -ne $data) { Set-Content -LiteralPath $receipt -Value 'T3 Model Router' }
        }
        foreach ($name in $remove) {
            $path = Join-Path $Directory $name
            if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Recurse -Force }
        }
        if ($owned -and (Test-Path -LiteralPath $Directory) -and !(Get-ChildItem -LiteralPath $Directory -Force)) { Remove-Item -LiteralPath $Directory }
    }
    if ($Uninstall -or $CleanInstall) {
        if (!$owned -and $saved) { throw "Cannot identify router data in $Directory. Choose the router installation folder." }
        if ($Uninstall -and !$installed -and !$usageOnly -and !$saved) { Write-End 'Nothing to remove.'; return }
        if (!$Keep -and !$Yes -and $saved) {
            Write-Step 'Router data' 'Settings, accounts, availability and routing rules'
            Write-Step 'History' 'Requests, plans, results and activity records'
            do {
                $choice = (Read-Answer 'Keep which? 1 Both [Enter]   2 Data only   3 History only   4 Neither   Q Quit').Trim()
            } until ($choice -match '^[1-4q]?$')
            if ($choice -eq 'q') { return }
            if ($choice) { $Keep = $keepOptions[[int]$choice - 1] }
        }
        if (!$Keep) { $Keep = 'All' }
        $delete = @{ All = ''; Data = 'history'; History = 'settings and routing data'; None = 'settings, routing data and history' }
        Write-Step 'Location' $Directory
        if ($saved -and $delete[$Keep] -and !(Confirm-Choice "Permanently delete router $($delete[$Keep])?" $false)) {
            Write-End 'Cancelled. Nothing changed.'
            return
        }
    }
    if ($Uninstall) {
        Wait-Closed
        Remove-Router
        Write-End 'Done.'
        return
    }

    if ($Install) {
        $chosen = @(Resolve-Parts ($Install -join ','))
        if (!$chosen) { throw "'$($Install -join ',')' is not a choice. Use router, theme and usage, or 1, 2 and 3." }
    } elseif ($Theme) {
        $chosen = 'router', 'theme'
    } elseif ($CleanInstall) {
        if ($usageOnly) { $chosen = @('usage') } else { $chosen = @('router') }
    } elseif ($Yes) {
        $chosen = @('router')
    } else {
        # Enter updates what is there.
        $usual = @(
            if ((Test-Path -LiteralPath (Join-Path $Directory 'RouterCli.exe')) -or (Get-Extension) -ne 'usage') { 'router' }
            if ((Get-Extension) -eq 'usage') { 'usage' }
        )
        $chosen = @(Read-Parts $usual)
    }
    $router = $chosen -contains 'router'
    $usage = $chosen -contains 'usage'
    if ($CleanInstall -and !$router -and (!$usage -or $installed)) { throw 'Include router for a clean install of the router.' }
    if ($usage -and !$router -and (Get-Extension) -eq 'full') {
        Write-Note 'The router extension you have already shows account usage. Choose 1 to update it.'
        $usage = $false
    }
    if ($router -or $usage) { Wait-Closed }

    $work = Join-Path ([IO.Path]::GetTempPath()) ('t3-model-router-' + [guid]::NewGuid())
    New-Item -ItemType Directory -Path $work | Out-Null
    try {
        # Missing or sample accounts mean a first install.
        $bindings = Join-Path $Directory 'bindings.local.json'
        $first = ($CleanInstall -and $Keep -in 'None','History') -or !(Test-Path -LiteralPath $bindings) -or (Get-Content -LiteralPath $bindings -Raw) -match 'codex_instance_id_from_t3'
        $t3 = Test-Path -LiteralPath (Join-Path $t3Home 'userdata')
        $missingT3 = 'T3 Code has not been set up for this Windows user. Install and open it once, then run this again.'
        $extension = $false
        $added = $false

        # 1. Find the files: beside this script, in a given ZIP, or in the release.
        #    An installed copy of this script fetches the release, so running it updates the router.
        if ($router -or $usage) {
            if (!$Package -and $here -and $Version -eq 'latest' -and !(Test-Path -LiteralPath (Join-Path $here 'RouterCli.exe')) -and
                (Test-Path -LiteralPath (Join-Path $here $zipName)) -and (Test-Path -LiteralPath (Join-Path $here "$zipName.sha256"))) {
                $Package = Join-Path $here $zipName
            }
            $beside = $here -and (Test-Path -LiteralPath (Join-Path $here 'RouterCli.exe')) -and ((!$CleanInstall -and $first) -or $here -ne $Directory)
            if (!$Package -and $beside) {
                $source = $here
            } else {
                if (!$Package) {
                    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
                    $from = if ($Version -eq 'latest') { "$releases/latest/download" } else { "$releases/download/$Version" }
                    $Package = Join-Path $work $zipName
                    Save-Download "$from/$zipName" $Package
                    Invoke-WebRequest -UseBasicParsing "$from/$zipName.sha256" -OutFile "$Package.sha256"
                }
                if (Test-Path -LiteralPath "$Package.sha256") {
                    $expected = ((Get-Content -LiteralPath "$Package.sha256" -Raw).Trim() -split '\s+')[0]
                    if ((Get-FileHash -LiteralPath $Package -Algorithm SHA256).Hash -ne $expected) { throw 'The download does not match its checksum. Try again.' }
                    Write-Step 'Checksum' 'verified'
                }
                $source = Join-Path $work 'files'
                # Expand-Archive draws a progress banner over the logo in Windows PowerShell.
                Add-Type -AssemblyName System.IO.Compression.FileSystem
                [IO.Compression.ZipFile]::ExtractToDirectory($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Package), $source)
            }
        }

        if ($CleanInstall) {
            # Validate the replacement before disconnecting a working installation.
            foreach ($name in $folders) {
                if (!(Test-Path -LiteralPath (Join-Path $source $name) -PathType Container)) { throw "Incomplete package. Missing $name." }
            }
            foreach ($name in $programs + 'install.ps1', 'Install-T3-Model-Router.cmd', 'bindings.local.json', 'routes.json', 'extension\prepare.cjs', 'extension\install.ps1') {
                $item = Get-Item -LiteralPath (Join-Path $source $name)
                if ($item.PSIsContainer -or !$item.Length) { throw "Invalid package file $name." }
            }
            foreach ($name in 'bindings.local.json', 'routes.json') {
                $null = Get-Content -LiteralPath (Join-Path $source $name) -Raw | ConvertFrom-Json
            }
            Wait-Closed
            Remove-Router
        }
        if ($router) {
            # 2. Install the app. Settings, routes and history stay as they are.
            Start-Step 'App' 'copying'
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
            Write-Step 'App' $Directory

            # 3. Accounts and MCP server.
            $connect = @('connect-t3')
            if ($first) { $connect += '--import-accounts' }
            if ($t3) {
                Start-Step 'T3 Code' 'connecting'
                $done = Invoke-Router $connect
                if ($done.accounts) { Write-Step 'Accounts' $done.accounts }
                elseif ($first -and !$done.needModel) { Write-Note 'No signed-in accounts found in T3 Code yet. Sign in there, then add them in the app, Accounts page.' }
                if ($done.needModel) { Write-Note "Add these in the app, Accounts page. They need a model ID: $($done.needModel -join ', ')" }
                if ($done.replaced) { Write-Note "The MCP entry pointed to $($done.replaced) before." }
                Write-Step 'MCP server' 'registered in T3 Code'
            } else {
                Write-Note $missingT3
            }

            # 4. Extension.
            if ($t3 -and !$SkipExtension -and ($resources = Get-Resources 'The extension')) {
                & node.exe (Join-Path $Directory 'extension\prepare.cjs') --check $resources | ForEach-Object { Write-Step 'Compatibility' $_.Trim() }
                if ($LASTEXITCODE) {
                    Write-Note 'Extension skipped. Check for a router release matching your T3 Code build. Routing in chat still works through the MCP server.'
                } elseif (Confirm-Choice 'Use the extension? T3 Code will load a patched copy of its interface from this PC.' $true) {
                    try {
                        Start-Step 'Extension' 'fitting it to your T3 Code'
                        $folder = Install-Extension $Directory @{ Cli = Join-Path $Directory 'RouterCli.exe' }
                        $extension = $true
                        Write-Step 'Extension' $folder
                    } catch {
                        Write-Note "Extension not installed. $($_.Exception.Message)"
                    }
                }
            }
        }

        # 5. Account usage on its own. The extension includes it.
        if ($usage -and !$extension -and (Get-Extension) -ne 'full') {
            if (!$t3) {
                Write-Note $missingT3
            } elseif (Get-Resources 'Account usage') {
                try {
                    Start-Step 'Account usage' 'fitting it to your T3 Code'
                    $null = Install-Extension $source @{ Usage = $true }
                    Write-Step 'Account usage' 'Open T3 Code, then Thread Details in a chat. Point at a card for the figures.'
                    $added = $true
                } catch {
                    Write-Note "Account usage not installed. $($_.Exception.Message)"
                }
            }
        }

        # 6. Theme. It has its own repository and installer, which asks for the look and accent color.
        if ($chosen -contains 'theme') {
            $before = $env:T3_THEME_ONLY
            Write-Step 'Theme' 'continues in its own setup'
            try {
                # Its installer offers these three parts too. They are chosen already.
                $env:T3_THEME_ONLY = '1'
                [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
                & ([scriptblock]::Create((Invoke-RestMethod -UseBasicParsing $themeSetup))) -Yes:$Yes
                $added = $true
            } catch {
                Write-Note "Theme not installed. $($_.Exception.Message)"
            } finally {
                $env:T3_THEME_ONLY = $before
            }
        }
        if (!$router) {
            if ($added) { Write-End 'Done.' } else { Write-End 'Nothing new was installed.' -Partial }
            return
        }

        # 7. Check the result.
        Start-Step 'Check' 'asking the router and MCP server'
        $mode = Invoke-Router 'mode'
        $reply = '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' | & (Join-Path $Directory 'RouterMcp.exe') --root $Directory | ConvertFrom-Json
        if ($LASTEXITCODE -or !$reply.result.tools) { throw 'The MCP server did not answer' }
        Write-Step 'Check' "Router and MCP server answer. $(@($reply.result.tools).Count) tools available"

        $next = @('Open T3 Code.')
        if ($extension) {
            $next += 'Turn on the Router switch beside the paperclip to route new requests.'
        } elseif (!$mode.autoRoute) {
            $next += 'Open T3 Model Router from the Start menu and turn on Automatic routing in General.'
        }
        $next += 'Accounts, models and rules are in the app: Start menu, T3 Model Router.'
        if ($extension) { Write-End 'Router and extension ready.' $next }
        else { Write-End 'Router ready. This run did not install the T3 Code extension.' $next -Partial }
    } finally {
        # An error left a line in progress.
        if ($ui.open) { Write-Host '' }
        Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
    }
} $PSScriptRoot

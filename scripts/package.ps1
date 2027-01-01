<#
.SYNOPSIS
  Builds and checks the release files. rust/build.ps1 calls this after compiling.
#>
param([Parameter(Mandatory)][string]$Bin, [Parameter(Mandatory)][string[]]$Names)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$work = Join-Path $root ('rust\target\package-' + [guid]::NewGuid())
$stage = Join-Path $work 'stage'
$check = Join-Path $work 'Extracted Router'
$file = 'T3-Model-Router-Windows-x64.zip'
$zip = Join-Path $work $file
$installers = "$PSScriptRoot\install.ps1", "$PSScriptRoot\Install-T3-Model-Router.cmd"
New-Item -ItemType Directory -Path "$stage\schemas", "$stage\docs", "$stage\extension" -Force | Out-Null
try {
    & "$PSScriptRoot\sign.ps1" -File ($Names | ForEach-Object { "$Bin\$_" })
    foreach ($name in $Names) { Copy-Item -LiteralPath "$Bin\$name" -Destination $stage }
    Copy-Item -LiteralPath $installers -Destination $stage
    Copy-Item -LiteralPath "$root\LICENSE" -Destination $stage
    Copy-Item -LiteralPath "$root\routes.json" -Destination $stage
    Copy-Item -LiteralPath "$root\bindings.example.json" -Destination "$stage\bindings.local.json"
    Copy-Item -Path "$root\schemas\*.json" -Destination "$stage\schemas"
    Copy-Item -Path "$root\docs\*.md" -Destination "$stage\docs"
    Copy-Item -Path "$root\extension\*" -Destination "$stage\extension" -Exclude 'tests' -Recurse
    & "$PSScriptRoot\sign.ps1" -File "$stage\install.ps1", "$stage\extension\install.ps1"
    Compress-Archive -Path "$stage\*" -DestinationPath $zip

    # Every file survives the round trip, and the programs work from the extracted folder.
    Expand-Archive -LiteralPath $zip -DestinationPath $check
    foreach ($item in Get-ChildItem $stage -File -Recurse) {
        $copy = $check + $item.FullName.Substring($stage.Length)
        if ((Get-FileHash -LiteralPath $copy).Hash -ne (Get-FileHash -LiteralPath $item.FullName).Hash) { throw "Corrupt entry $copy" }
    }
    foreach ($name in $Names) {
        $text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$check\$name"))
        if ($text -match '(?i)(vcruntime|msvcp)\d+\w*\.dll') { throw "$name needs $($Matches[0]), which a new PC may not have" }
    }
    $preview = & "$check\Preview.exe" --json 'Inspect the code and add tests' | ConvertFrom-Json
    if ($LASTEXITCODE -or !$preview.offline -or !$preview.tasks.Count) { throw 'Preview failed' }
    & "$check\RouterCli.exe" --workspace Demo plan 'Implement search and test it' | Out-Null
    if ($LASTEXITCODE) { throw 'Planning failed' }
    $dry = & "$check\RouterCli.exe" --workspace Demo dry-run --all --json | ConvertFrom-Json
    if ($LASTEXITCODE -or !$dry.steps.Count) { throw 'Dry run failed' }
    $reply = '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"router_mode","arguments":{}}}' |
        & "$check\RouterMcp.exe" --root $check | ConvertFrom-Json
    if ($LASTEXITCODE -or $reply.result.isError) { throw 'MCP call failed' }
    $mode = $reply.result.content[0].text | ConvertFrom-Json
    if ($mode.autoRoute -ne $false -or $mode.fallback -ne 'Off' -or $mode.autoExecute -ne 'ConfirmFirst') { throw 'Unexpected release defaults' }

    ((Get-FileHash $zip).Hash + '  ' + $file) | Set-Content "$zip.sha256" -Encoding ascii
    & "$PSScriptRoot\test-install.ps1" -Package $zip

    $out = Join-Path $root 'release'
    New-Item -ItemType Directory -Path $out -Force | Out-Null
    Copy-Item -LiteralPath (@($zip, "$zip.sha256") + ($installers | ForEach-Object { Join-Path $stage (Split-Path $_ -Leaf) })) -Destination $out -Force
    Write-Host "Verified release files in $out"
} finally {
    if ((Resolve-Path -LiteralPath $work).Path -eq $work -and (Split-Path $work -Parent) -eq "$root\rust\target") {
        Remove-Item -LiteralPath $work -Recurse -Force
    }
}

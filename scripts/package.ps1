param([Parameter(Mandatory)][string]$Bin, [Parameter(Mandatory)][string[]]$Names)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$work = Join-Path $root ('rust\target\package-' + [guid]::NewGuid())
$stage = Join-Path $work 'stage'
$check = Join-Path $work 'Extracted Router'
$file = 'T3-Model-Router-Windows-x64.zip'
$zip = Join-Path $work $file
New-Item -ItemType Directory -Path "$stage\schemas" -Force | Out-Null
try {
    foreach ($name in $Names) {
        Copy-Item -LiteralPath "$Bin\$name" -Destination $stage
    }
    Copy-Item -LiteralPath "$root\schemas\plan.json","$root\schemas\handoff.json" -Destination "$stage\schemas"
    Copy-Item -LiteralPath "$root\routes.json","$root\docs\INSTALL.md","$root\rust\README.md","$root\docs\GLOBAL_RULE_TEMPLATE.md" -Destination $stage
    Copy-Item -LiteralPath "$root\bindings.example.json" -Destination "$stage\bindings.local.json"
    Compress-Archive -Path "$stage\*" -DestinationPath $zip
    Expand-Archive -LiteralPath $zip -DestinationPath $check
    foreach ($item in Get-ChildItem $stage -File -Recurse) {
        $copy = $check + $item.FullName.Substring($stage.Length)
        if ((Get-FileHash -LiteralPath $copy).Hash -ne (Get-FileHash -LiteralPath $item.FullName).Hash) { throw "Corrupt entry $copy" }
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
    $out = Join-Path $root 'release'
    New-Item -ItemType Directory -Path $out -Force | Out-Null
    Copy-Item -LiteralPath $zip -Destination $out -Force
    ((Get-FileHash $zip).Hash + '  ' + $file) | Set-Content "$out\$file.sha256" -Encoding ascii
    Write-Host "Verified Windows package in $out"
} finally {
    if ((Resolve-Path -LiteralPath $work).Path -eq $work -and (Split-Path $work -Parent) -eq "$root\rust\target") {
        Remove-Item -LiteralPath $work -Recurse -Force
    }
}

<#
.SYNOPSIS
  Builds a release in target\package: the zip with the program and the plugin, its checksum, and the marketplace file
  that pins this zip by its checksum. The unpacked zip is a plugin for Claude Code, Codex and Antigravity.
.DESCRIPTION
  The version and the address of the repository come from .claude-plugin\plugin.json. See docs\releasing.md.
#>
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$out = Join-Path $root 'target\package'
$stage = Join-Path $out 'offhandy'

$plugin = Get-Content "$root\.claude-plugin\plugin.json" -Raw -Encoding UTF8 | ConvertFrom-Json
$cargo = (Select-String -LiteralPath "$root\Cargo.toml" -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if ($cargo -ne $plugin.version) { throw "Cargo.toml says version $cargo, .claude-plugin\plugin.json says $($plugin.version)" }

& "$PSScriptRoot\build.ps1" | Out-Host

if (Test-Path $out) { [IO.Directory]::Delete($out, $true) }
New-Item "$stage\.claude-plugin", "$stage\bin", "$stage\scripts" -ItemType Directory -Force | Out-Null
Copy-Item "$root\target\release\offhandy.exe" "$stage\bin"
Copy-Item "$root\.claude-plugin\plugin.json" "$stage\.claude-plugin"
Copy-Item "$root\scripts\install.ps1" "$stage\scripts"

# Codex and Antigravity read these files instead of .claude-plugin\plugin.json. The folder is also a marketplace of its own.
$schema = 'https://agent-plugins.org/schemas/1.0.0'
$server = [ordered]@{ type = 'stdio'; command = './bin/offhandy.exe'; args = @('mcp'); cwd = '${PLUGIN_ROOT}' }
$json = @{
    'plugin.json'                     = [ordered]@{ '$schema' = "$schema/plugin.schema.json"; name = $plugin.name; version = $plugin.version; description = $plugin.description }
    'mcp.json'                        = [ordered]@{ '$schema' = "$schema/mcp.schema.json"; mcpServers = @{ offhandy = $server } }
    'mcp_config.json'                 = @{ mcpServers = @{ offhandy = $server } }
    '.claude-plugin\marketplace.json' = [ordered]@{ name = $plugin.name; owner = $plugin.author; plugins = @([ordered]@{ name = $plugin.name; description = $plugin.description; source = './' }) }
}
foreach ($file in $json.Keys) { [IO.File]::WriteAllText("$stage\$file", ($json[$file] | ConvertTo-Json -Depth 5)) }
Copy-Item "$root\skills", "$root\agents", "$root\hooks", "$root\types", "$root\assets" $stage -Recurse
Copy-Item "$root\README.md", "$root\SECURITY.md", "$root\CHANGELOG.md", "$root\LICENSE" $stage
# Links to files that are not in the zip lead to the repository, at this version.
foreach ($file in 'README.md', 'SECURITY.md') {
    $text = [IO.File]::ReadAllText("$stage\$file") -replace '\]\(\.\./\.\./', "]($($plugin.repository)/" -replace '\]\((?!https?:|#|SECURITY\.md|LICENSE|skills/)', "]($($plugin.repository)/blob/v$($plugin.version)/"
    [IO.File]::WriteAllText("$stage\$file", $text)
}

# The licences of the crates that are part of the program ask for their text to go with it.
$crates = cargo tree --locked --edges normal --prefix none --format '{p}' --manifest-path "$root\Cargo.toml" |
    ForEach-Object { ($_ -split ' ')[0, 1] -join '-' -replace '-v(?=\d)', '-' } | Where-Object { $_ -notlike 'offhandy-*' } | Sort-Object -Unique
$registry = Join-Path $(if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }) 'registry\src'
$texts = [ordered]@{} # a text, and the crates that have it
foreach ($crate in $crates) {
    $files = Get-ChildItem "$registry\*\$crate\*" -File | Where-Object { $_.Name -match '^(LICEN[SC]E|COPYING|NOTICE|UNLICENSE)' }
    if (-not $files) { throw "There is no licence text for $crate" }
    foreach ($file in $files) {
        $text = [IO.File]::ReadAllText($file.FullName).Replace("`r", '').Trim()
        if (-not $texts.Contains($text)) { $texts[$text] = @() }
        if ($texts[$text] -notcontains $crate) { $texts[$text] += $crate }
    }
}
$all = $texts.GetEnumerator() | ForEach-Object { "==== $($_.Value -join ', ')`n`n$($_.Key)`n" }
[IO.File]::WriteAllText("$stage\THIRD-PARTY-LICENSES.txt", $all -join "`n")
# The standard library of Rust is part of the program too, and its folder has the licenses.
Push-Location $root # rust-toolchain.toml there says which Rust
try { $rust = rustc --print sysroot } finally { Pop-Location }
Copy-Item "$rust\share\doc\rust\COPYRIGHT-library.html" $stage

# Names in a fixed order and one fixed time, so that the same files always make the same zip.
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$name = "offhandy-$($plugin.version)-windows-x64.zip"
$zip = [IO.Compression.ZipFile]::Open("$out\$name", 'Create')
$files = [IO.Directory]::GetFiles($stage, '*', 'AllDirectories')
[Array]::Sort($files, [StringComparer]::Ordinal)
foreach ($file in $files) {
    $entry = $zip.CreateEntry($file.Substring($out.Length + 1).Replace('\', '/'), 'Optimal')
    $entry.LastWriteTime = [DateTimeOffset]::new(2000, 1, 1, 0, 0, 0, [TimeSpan]::Zero)
    $to = $entry.Open()
    $bytes = [IO.File]::ReadAllBytes($file)
    $to.Write($bytes, 0, $bytes.Length)
    $to.Dispose()
}
$zip.Dispose()

$hash = (Get-FileHash "$out\$name" -Algorithm SHA256).Hash.ToLowerInvariant()
[IO.File]::WriteAllText("$out\SHA256SUMS", "$hash  $name`n")

$url = "$($plugin.repository)/releases/download/v$($plugin.version)/$name"
$market = [IO.File]::ReadAllText("$root\.claude-plugin\marketplace.json")
$market = $market -replace '"url": "[^"]*"', "`"url`": `"$url`"" -replace '"sha256": "[^"]*"', "`"sha256`": `"$hash`""
[IO.File]::WriteAllText("$out\marketplace.json", $market)

Write-Host "$out\$name"
Write-Host "sha256 $hash"

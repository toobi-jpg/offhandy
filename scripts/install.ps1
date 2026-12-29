<#
.SYNOPSIS
  Installs or updates Offhandy for the current user, or removes it again. It needs no admin rights.
.DESCRIPTION
  Puts offhandy.exe into %USERPROFILE%\.offhandy\bin and that folder on your PATH, and the skill and the agent into
  %USERPROFILE%\.claude. OFFHANDY_HOME and CLAUDE_CONFIG_DIR name other folders. In a checkout of the source it builds the
  program first. Then it shows what it will change and asks before it installs anything. Run it again to update.
  With the Claude Code plugin you do not need this script. Use one of the two, not both.
.PARAMETER Uninstall
  Takes all of that back. Your browser profile, notes and settings stay, unless you say yes to a second question.
  With another OFFHANDY_HOME, delete the file %USERPROFILE%\.offhandy\hands yourself: it switches on the real mouse and keyboard.
.PARAMETER Yes
  Asks nothing. With -Uninstall, the browser profile, notes and settings stay.
.PARAMETER NoPath
  Leaves your PATH alone.
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\install.ps1
#>
[CmdletBinding()]
param([switch]$Uninstall, [switch]$Yes, [switch]$NoPath)

$ErrorActionPreference = 'Stop'
$source = Split-Path $PSScriptRoot
# The program takes only a full path there too. A relative one would get onto the PATH, and mean another folder in each window.
$offhandy = if ($env:OFFHANDY_HOME -match '^([a-z]:|\\)[\\/]') { [IO.Path]::GetFullPath($env:OFFHANDY_HOME) } else { Join-Path $env:USERPROFILE '.offhandy' }
$claude = if ($env:CLAUDE_CONFIG_DIR) { $env:CLAUDE_CONFIG_DIR } else { Join-Path $env:USERPROFILE '.claude' }
$bin = Join-Path $offhandy 'bin'
$exe = Join-Path $bin 'offhandy.exe'
$ours = '^offhandy(\.new|\.old-[0-9a-f]{32})?\.exe$'
$skill = Join-Path $claude 'skills\offhandy'
$agent = Join-Path $claude 'agents\offhandy-hands.md'

function Confirm-Change([string]$Question) {
    (Read-Host "$Question (y/n)") -eq 'y'
}

# Adds the folder of the program to the PATH of this user, or removes it. The other entries stay as they are, also those
# with a %VARIABLE% in them, which [Environment]::SetEnvironmentVariable would write out in full.
function Set-UserPath([bool]$Add) {
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
    $old = [string]$key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
    $new = @($old -split ';' | Where-Object { $_.TrimEnd('\') -ne $bin }) -join ';'
    if ($Add) { $new = (@($new.TrimEnd(';'), $bin) | Where-Object { $_ }) -join ';' }
    if ($new -ne $old) {
        $key.SetValue('Path', $new, 'ExpandString')
        [Environment]::SetEnvironmentVariable('OFFHANDY_PATH_CHANGED', $null, 'User') # tells the open windows about it
    }
    $key.Close()
}

function Remove-Part([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path)) { return }
    $folder = Test-Path -LiteralPath $Path -PathType Container
    # Remove-Item would also empty the folder behind a link. A program that has just ended can hold its files for a moment.
    $delete = { if ($folder) { [IO.Directory]::Delete($Path, $true) } else { Remove-Item -LiteralPath $Path -Force -ErrorAction Stop } }
    for ($try = 1; $try -lt 20; $try++) {
        try { & $delete; return } catch { Start-Sleep -Milliseconds 500 }
    }
    & $delete
}

# The program in the release zip, or a fresh build in a checkout of the source.
function Get-Program {
    $ready = Join-Path $source 'bin\offhandy.exe'
    if (Test-Path -LiteralPath $ready) { return $ready }
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        throw 'There is no bin\offhandy.exe here and no cargo to build it. Take the zip of a release, or install Rust from https://rustup.rs'
    }
    & (Join-Path $PSScriptRoot 'build.ps1') | Out-Host
    Join-Path $source 'target\release\offhandy.exe'
}

function Install-Offhandy {
    $program = Get-Program
    Write-Host "Offhandy for this user. No admin rights needed. This will change:"
    Write-Host "  program  $exe"
    Write-Host "  skill    $skill"
    Write-Host "  agent    $agent"
    if (-not $NoPath) { Write-Host "  PATH     adds $bin" }
    if (-not ($Yes -or (Confirm-Change 'Go on?'))) { Write-Host 'Nothing was changed.'; exit 1 }

    New-Item $bin, (Split-Path $skill), (Split-Path $agent) -ItemType Directory -Force | Out-Null
    Get-ChildItem -LiteralPath $bin -File | Where-Object { $_.Name -match $ours -and $_.FullName -ne $exe } |
        Remove-Item -ErrorAction SilentlyContinue
    $new = Join-Path $bin 'offhandy.new.exe' # the old one goes only when this one is complete
    Copy-Item -LiteralPath $program $new -Force
    (Get-Item -LiteralPath $new).LastWriteTime = Get-Date # by this time the engine knows a new version
    if (Test-Path -LiteralPath $exe) {
        # Windows lets nobody write over a program that runs, but it can be renamed. The old engine finishes its work,
        # sees that there is a new file, and ends.
        Rename-Item -LiteralPath $exe "offhandy.old-$([Guid]::NewGuid().ToString('N')).exe"
    }
    Rename-Item -LiteralPath $new 'offhandy.exe'

    Remove-Part $skill
    Copy-Item -LiteralPath (Join-Path $source 'skills\offhandy') $skill -Recurse
    # In the plugin this agent has only the tool of the plugin. Here there is none, so it needs a shell and Read for the pictures.
    $text = [IO.File]::ReadAllText((Join-Path $source 'agents\offhandy-hands.md')) -replace '(?m)^tools: .*', 'tools: Bash, PowerShell, Read'
    [IO.File]::WriteAllText($agent, $text)
    if (-not $NoPath) { Set-UserPath $true }

    Write-Host "Installed: $(& $exe --version)"
    Write-Host 'Claude Code: start a new session. Claude Desktop, Cursor and other MCP clients: now add the server to the settings of the client, as https://github.com/toobi-jpg/offhandy/blob/main/INSTALL.md shows.'
}

function Uninstall-Offhandy {
    Write-Host 'This will remove Offhandy for this user:'
    Write-Host "  program  $exe"
    Write-Host "  skill    $skill"
    Write-Host "  agent    $agent"
    if (-not $NoPath) { Write-Host "  PATH     removes $bin" }
    if (-not ($Yes -or (Confirm-Change 'Go on?'))) { Write-Host 'Nothing was changed.'; exit 1 }

    # A running engine ends here, and its own Chrome with it. The live view ends by itself then, maybe before its turn comes.
    # With another OFFHANDY_HOME the folder can hold other programs of the user: those stay.
    Get-Process | Where-Object { $_.Path -and (Split-Path $_.Path) -eq $bin -and (Split-Path $_.Path -Leaf) -match $ours } | ForEach-Object {
        try { $_.Kill(); $null = $_.WaitForExit(10000) } catch { Write-Verbose "$_" }
    }
    Get-ChildItem -LiteralPath $bin -File -ErrorAction SilentlyContinue | Where-Object { $_.Name -match $ours } | ForEach-Object { Remove-Part $_.FullName }
    if ((Test-Path -LiteralPath $bin) -and -not (Get-ChildItem -LiteralPath $bin -Force)) { Remove-Part $bin }
    $skill, $agent | ForEach-Object { Remove-Part $_ }
    if (-not $NoPath) { Set-UserPath $false }

    # What --look has left, and downloads that were not complete. Only files with the names that Offhandy and Chrome give them: with
    # another OFFHANDY_HOME these can be the user's own folders.
    $left = @{ pictures = '^offhandy-\d+-'; downloads = '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}(\.crdownload)?$' }
    foreach ($name in $left.Keys) {
        $folder = Join-Path $offhandy $name
        if (-not (Test-Path -LiteralPath $folder)) { continue }
        Get-ChildItem -LiteralPath $folder -File | Where-Object { $_.Name -match $left[$name] } | ForEach-Object { [IO.File]::Delete($_.FullName) }
        if (-not (Get-ChildItem -LiteralPath $folder -Force)) { Remove-Part $folder }
    }

    # Only now, because an engine that was still running can have written more.
    $data = @(Get-ChildItem -LiteralPath $offhandy -Force -ErrorAction SilentlyContinue |
            Where-Object { $_.Name -match '^chrome(-|$)|^(hands|live)$|^(notes|places|faults|settings)(\.|$)' } | ForEach-Object { $_.FullName })
    if ($data) {
        Write-Host 'Your own data is still there. The folder "chrome" holds the sign-ins of the browser of Offhandy:'
        $data | ForEach-Object { Write-Host "  $_" }
        if (-not $Yes -and (Confirm-Change 'Delete these for good?')) { $data | ForEach-Object { Remove-Part $_ } }
    }
    if ((Test-Path -LiteralPath $offhandy) -and -not (Get-ChildItem -LiteralPath $offhandy -Force)) { Remove-Part $offhandy }
    Write-Host 'Offhandy is removed.'
}

if ($Uninstall) { Uninstall-Offhandy } else { Install-Offhandy }

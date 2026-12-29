<#
.SYNOPSIS
  Tests scripts\install.ps1 with the package in target\package: install, update while the program runs, and remove.
.DESCRIPTION
  Works in a temporary home folder and with a temporary copy of the user's part of the registry. Your own installation,
  your PATH and your Claude Code settings stay as they are. Run scripts\package.ps1 first.
#>
[CmdletBinding()]
param([string]$Package)

$ErrorActionPreference = 'Stop'
if (-not $Package) { $Package = Join-Path (Split-Path $PSScriptRoot) 'target\package\offhandy' }
$install = Join-Path $Package 'scripts\install.ps1'
$temp = Join-Path ([IO.Path]::GetTempPath()) "offhandy-install-$([Guid]::NewGuid().ToString('N'))"
$bin = "$temp\.offhandy\bin"
$exe = "$bin\offhandy.exe"
$skill = "$temp\.claude\skills\offhandy"
$agent = "$temp\.claude\agents\offhandy-hands.md"
$failed = 0

function Test-That([string]$What, [bool]$Ok) {
    Write-Host "$(if ($Ok) { 'ok    ' } else { 'FAILED' }) $What"
    if (-not $Ok) { $script:failed++ }
}

# The answers to the questions of the script, in order. A function goes before the cmdlet of the same name.
$answers = [Collections.Generic.Queue[string]]::new()
function Read-Host { if ($answers.Count) { $answers.Dequeue() } else { throw 'The script asks a question that this test does not expect' } }

function Get-TestPath { $key.OpenSubKey('Environment').GetValue('Path', $null, 'DoNotExpandEnvironmentNames') }

# From here on, HKEY_CURRENT_USER is an empty key, for this process only.
Add-Type -Namespace Test -Name Registry -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("advapi32.dll")]
public static extern int RegOverridePredefKey(System.IntPtr key, System.IntPtr other);
'@
$user = [IntPtr]::new(-2147483647) # HKEY_CURRENT_USER
$name = "Software\offhandy-install-test-$PID"
$key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($name)
$before = '%USERPROFILE%\tools;C:\Example\bin'
$key.CreateSubKey('Environment').SetValue('Path', $before, 'ExpandString')

$saved = @{}
foreach ($variable in 'USERPROFILE', 'OFFHANDY_HOME', 'CLAUDE_CONFIG_DIR') { $saved[$variable] = [Environment]::GetEnvironmentVariable($variable) }
$running = $null
try {
    if ([Test.Registry]::RegOverridePredefKey($user, $key.Handle.DangerousGetHandle())) { throw 'The registry could not be replaced for this test' }
    $env:USERPROFILE = $temp
    $env:OFFHANDY_HOME = $env:CLAUDE_CONFIG_DIR = $null
    New-Item "$temp\.claude\skills\other" -ItemType Directory -Force | Out-Null

    $answers.Enqueue('n')
    & $install | Out-Null
    Test-That 'a "no" changes nothing' (-not (Test-Path "$temp\.offhandy") -and -not (Test-Path $skill) -and (Get-TestPath) -eq $before)

    $env:OFFHANDY_HOME = 'tools'
    $answers.Enqueue('n')
    Test-That 'a relative OFFHANDY_HOME does not count, as in the program' ("$(& $install 6>&1)" -match "program  $([regex]::Escape($exe))")
    $env:OFFHANDY_HOME = $null

    $answers.Enqueue('y')
    & $install | Out-Null
    Test-That 'the program is there, runs, and takes no orders from tests' ((& $exe --version) -match '^offhandy \d+\.\d+\.\d+$')
    Test-That 'the skill and the agent are there' ((Test-Path "$skill\SKILL.md") -and (Test-Path "$skill\references\websites.md") -and (Test-Path $agent))
    Test-That 'the agent has a shell here, where the tool of the plugin is missing' ([bool](Select-String -LiteralPath $agent -Pattern '^tools: Bash, PowerShell, Read$'))
    Test-That 'the PATH has one more entry and keeps its variables' ((Get-TestPath) -eq "$before;$bin")

    # An update replaces a program that runs, and a file of the skill that the new version no longer has.
    $running = Start-Process $exe '--engine' -PassThru -WindowStyle Hidden
    Start-Sleep -Milliseconds 500
    Set-Content "$skill\references\old.md" 'from an older version'
    Set-Content "$bin\offhandy.old-mine.exe" 'a copy that the user keeps'
    & $install -Yes | Out-Null
    Test-That 'an update works while the program runs' ((& $exe --version) -match '\d+\.\d+\.\d+')
    Test-That 'an update leaves no old files in the skill' (-not (Test-Path "$skill\references\old.md") -and (Test-Path "$skill\SKILL.md"))
    Test-That 'an update keeps what the user has put beside the program' (Test-Path "$bin\offhandy.old-mine.exe")
    Test-That 'an update adds nothing to the PATH' ((Get-TestPath) -eq "$before;$bin")

    function Copy-Item { throw 'There is not enough space on the disk' }
    try { & $install -Yes | Out-Null } catch { Write-Verbose "$_" }
    Remove-Item function:Copy-Item
    Test-That 'an update that breaks off leaves the old program there' ((Test-Path $exe) -and (& $exe --version) -match '\d+\.\d+\.\d+')
    & $install -Yes | Out-Null

    # Somebody who works on the skill has a link there to their checkout.
    New-Item "$temp\.offhandy\chrome\Default", "$temp\.offhandy\chrome-edge" -ItemType Directory -Force | Out-Null
    Set-Content "$temp\.offhandy\chrome\Default\Cookies", "$temp\.offhandy\notes.md", "$temp\.offhandy\settings" 'mine'
    New-Item "$temp\.offhandy\pictures", "$temp\.offhandy\downloads" -ItemType Directory -Force | Out-Null
    Set-Content "$temp\.offhandy\pictures\offhandy-1-0123456789abcdef.png", "$temp\.offhandy\pictures\holiday.png" 'a picture'
    Set-Content "$temp\.offhandy\downloads\$([Guid]::NewGuid()).crdownload", "$temp\.offhandy\downloads\report.pdf" 'a file'
    Copy-Item "$env:SystemRoot\System32\PING.EXE" "$bin\other.exe" # a program of the user, which runs
    $other = Start-Process "$bin\other.exe" '-n 300 127.0.0.1' -WindowStyle Hidden -PassThru
    Move-Item $skill "$temp\checkout"
    New-Item $skill -ItemType Junction -Value "$temp\checkout" | Out-Null
    # The live view ends by itself together with the engine: then nobody can end it any more.
    function Get-Process {
        $view = [pscustomobject]@{ Path = $exe }
        $view | Add-Member ScriptMethod Kill { throw [InvalidOperationException]::new('The process has exited') }
        $view | Add-Member ScriptMethod WaitForExit { $true }
        Microsoft.PowerShell.Management\Get-Process @args
        $view
    }
    try { & $install -Uninstall -Yes | Out-Null } catch { Write-Verbose "$_" }
    Remove-Item function:Get-Process
    Test-That 'removing takes the program, the skill, the agent and the PATH entry' (-not (Test-Path $exe) -and -not (Test-Path "$bin\offhandy.new.exe") -and -not (Test-Path $skill) -and -not (Test-Path $agent) -and (Get-TestPath) -eq $before)
    Test-That 'removing keeps other programs in the same folder, and does not end them' ("$(Get-ChildItem $bin -Name)" -eq 'offhandy.old-mine.exe other.exe' -and -not $other.HasExited)
    $other.Kill()
    $other.WaitForExit()
    if (Test-Path $bin) { [IO.Directory]::Delete($bin, $true) }
    Test-That 'removing ends the program that runs' ($running.WaitForExit(5000))
    Test-That 'removing keeps the browser profile and the notes' ((Test-Path "$temp\.offhandy\chrome\Default\Cookies") -and (Test-Path "$temp\.offhandy\notes.md"))
    Test-That 'removing takes the pictures of --look, and no other one' ("$(Get-ChildItem "$temp\.offhandy\pictures" -Name)" -eq 'holiday.png')
    Test-That 'removing takes unfinished downloads, and no other file' ("$(Get-ChildItem "$temp\.offhandy\downloads" -Name)" -eq 'report.pdf')
    'pictures\holiday.png', 'downloads\report.pdf' | ForEach-Object { [IO.File]::Delete("$temp\.offhandy\$_") }
    Test-That 'removing keeps what a link points to, and the other skills' ((Test-Path "$temp\checkout\SKILL.md") -and (Test-Path "$temp\.claude\skills\other"))

    'y', 'n', 'y', 'y' | ForEach-Object { $answers.Enqueue($_) }
    & $install -Uninstall | Out-Null
    Test-That 'a "no" to the second question keeps the browser profile' (Test-Path "$temp\.offhandy\chrome\Default\Cookies")
    # Every other file that the program can leave there. The last one comes from an engine that still runs at the first question.
    New-Item "$temp\.offhandy\live" -ItemType Directory | Out-Null
    'live\s1.json', 'hands', 'settings.lock', 'settings.new', 'settings.damaged.txt', 'faults.path', 'faults.waiting.md', 'faults.moving.lock' |
        ForEach-Object { Set-Content "$temp\.offhandy\$_" 'mine' }
    'notes', 'places', 'faults' | ForEach-Object { Set-Content "$temp\.offhandy\$_.md", "$temp\.offhandy\$_.lock", "$temp\.offhandy\$_.new", "$temp\.offhandy\$_.damaged.md" 'mine' }
    function Get-Process {
        Set-Content "$temp\.offhandy\faults.waiting.lock" 'mine'
        Microsoft.PowerShell.Management\Get-Process @args
    }
    & $install -Uninstall | Out-Null
    Remove-Item function:Get-Process
    $left = "$(Get-ChildItem "$temp\.offhandy" -Name -ErrorAction SilentlyContinue)"
    Test-That "a `"yes`" to it deletes the profile, all other data and the empty folder$(if ($left) { ", but these stay: $left" })" (-not (Test-Path "$temp\.offhandy"))
    Test-That 'every question was asked' ($answers.Count -eq 0)
} finally {
    $running, $other | Where-Object { $_ -and -not $_.HasExited } | ForEach-Object { $_.Kill() }
    [Test.Registry]::RegOverridePredefKey($user, [IntPtr]::Zero) | Out-Null
    $key.Close()
    [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKeyTree($name)
    foreach ($variable in $saved.Keys) { [Environment]::SetEnvironmentVariable($variable, $saved[$variable]) }
    if (Test-Path $temp) { [IO.Directory]::Delete($temp, $true) }
}
if ($failed) { Write-Host "$failed failed"; exit 1 }
Write-Host 'All passed'

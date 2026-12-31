# Pastes into real terminal windows and checks that the text arrives on one line and nothing
# runs before Enter. Takes over the keyboard focus, so run it on a CI machine, not your own.
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/start-limited.ps1"
$work = Join-Path ([IO.Path]::GetTempPath()) 'hanasu-terminals'
New-Item -ItemType Directory -Force $work | Out-Null
Set-Content "$work/read.cmd" "@echo off`r`nset /p line=`r`n>`"%~dp0typed.txt`" echo(%line%" -Encoding ascii
$read = "$work\read.cmd"
# Git Bash runs its own shell. Command Prompt can't read a line there.
$unix = $work -replace '\\', '/'
[IO.File]::WriteAllText("$work/read.sh", "read -r line`nprintf '%s\n' `"`$line`" > '$unix/typed.txt'`nsleep 1`n")

$terminal = Invoke-RestMethod https://api.github.com/repos/microsoft/terminal/releases/latest
$asset = $terminal.assets | Where-Object { $_.name -match '_x64\.zip$' } | Select-Object -First 1
Invoke-WebRequest $asset.browser_download_url -OutFile "$work/terminal.zip"
Expand-Archive "$work/terminal.zip" "$work/terminal" -Force
$windowsTerminal = (Get-ChildItem "$work/terminal" -Recurse -Filter WindowsTerminal.exe | Select-Object -First 1).FullName

$failed = @()
foreach ($t in @(
    @{ name = 'Console window'; program = 'cmd.exe'; exe = "$env:SystemRoot\System32\conhost.exe"; arguments = "cmd.exe /c `"$read`"" },
    @{ name = 'Git Bash (mintty)'; program = 'mintty.exe'; exe = 'C:\Program Files\Git\usr\bin\mintty.exe'; arguments = "/usr/bin/bash `"$unix/read.sh`"" },
    @{ name = 'Windows Terminal'; program = 'windowsterminal.exe'; exe = $windowsTerminal; arguments = "cmd.exe /c `"$read`"" }
)) {
    Remove-Item "$work/typed.txt" -ErrorAction SilentlyContinue
    $env:HANASU_TERMINAL = $t.program
    $env:HANASU_TYPED = "$work\typed.txt"
    [void][Limited]::Start("`"$($t.exe)`" $($t.arguments)")
    cargo test --locked --jobs 2 pastes_one_line_into_a_real_terminal -- --ignored --nocapture
    if ($LASTEXITCODE) { $failed += $t.name; "FAILED: $($t.name)" } else { "ok: $($t.name)" }
    # Only what this script opened: the machine's own terminal has administrator rights.
    Get-Process WindowsTerminal, OpenConsole, mintty, conhost, cmd -ErrorAction SilentlyContinue |
        Where-Object { [Limited]::Elevated($_.Id) -eq '0' } | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep 1
}
if ($failed) { throw "Pasting failed in: $($failed -join ', ')" }

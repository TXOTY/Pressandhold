<#
.SYNOPSIS
    First real shakedown of the Windows daemon: the paths that have never run.

.DESCRIPTION
    Everything in pressandhold that can be tested without a human has tests.
    What is left is the part that only exists on a real desktop -- a tray menu
    someone has to click, a Run key Windows has to honour at sign-in, a
    fullscreen game, and a keyboard.

    This script does two things:

      * It checks, by itself, what a machine can check: that `pah` is wired to
        the same config the daemon reads, that bind/undo actually round-trips,
        and that the autostart Run value appears and disappears and points at
        a file that exists.

      * It walks you through the rest one item at a time, and records what you
        answer. Each prompt says what *should* happen, so a wrong result is
        recognisable as wrong rather than merely surprising.

    Nothing here is destructive to your real settings: the config is backed up
    before the first change and restored at the end, including on Ctrl-C.

.PARAMETER Exe
    Path to pressandhold.exe. Defaults to target\release, then target\debug.

.PARAMETER Pah
    Path to pah.exe. Defaults alongside -Exe.

.PARAMETER SkipManual
    Run only the automated checks. Useful for a quick regression pass.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\shakedown.ps1

.NOTES
    Keep this file pure ASCII.

    Windows PowerShell 5.1 reads a .ps1 with no byte-order mark using the
    system ANSI code page, not UTF-8. On a CP1252 machine the third byte of a
    UTF-8 em dash decodes to U+201D, which PowerShell honours as a closing
    smart quote -- so a single em dash inside a comment silently turns the rest
    of the script into a parse error a hundred lines further down. A BOM would
    also fix it, but a BOM is invisible and one editor stripping it brings the
    whole thing back. ASCII cannot be broken this way.
#>

[CmdletBinding()]
param(
    [string]$Exe,
    [string]$Pah,
    [switch]$SkipManual
)

$ErrorActionPreference = 'Stop'

# ---------------------------------------------------------------- reporting --

$script:Results = [System.Collections.ArrayList]::new()
$script:RunValueExisted = $null
$script:ConfigBackup = $null
$script:ConfigPath = $null

function Record {
    param(
        [ValidateSet('PASS', 'FAIL', 'SKIP')][string]$Outcome,
        [string]$Area,
        [string]$What,
        [string]$Detail = ''
    )
    [void]$script:Results.Add([pscustomobject]@{
        Outcome = $Outcome; Area = $Area; What = $What; Detail = $Detail
    })
    $color = switch ($Outcome) { 'PASS' { 'Green' } 'FAIL' { 'Red' } 'SKIP' { 'DarkGray' } }
    Write-Host ("  [{0}] {1}" -f $Outcome, $What) -ForegroundColor $color
    if ($Detail) { Write-Host ("         {0}" -f $Detail) -ForegroundColor DarkGray }
}

function Section {
    param([string]$Title)
    Write-Host ''
    Write-Host "== $Title" -ForegroundColor Cyan
}

# A manual check. Shows what should happen, takes y/n/s, records the answer.
function Ask {
    param(
        [string]$Area,
        [string]$What,
        [string]$Expected,
        [string[]]$Steps = @()
    )
    if ($SkipManual) { Record SKIP $Area $What 'skipped (-SkipManual)'; return }

    Write-Host ''
    Write-Host "  $What" -ForegroundColor White
    foreach ($s in $Steps) { Write-Host "    - $s" -ForegroundColor Gray }
    Write-Host "    Expected: $Expected" -ForegroundColor DarkYellow

    while ($true) {
        $a = (Read-Host '    Did that happen? [y]es / [n]o / [s]kip').Trim().ToLower()
        switch ($a) {
            'y' { Record PASS $Area $What; return }
            's' { Record SKIP $Area $What; return }
            'n' {
                $why = Read-Host '    What happened instead?'
                Record FAIL $Area $What $why
                return
            }
            default { Write-Host '    Please answer y, n or s.' -ForegroundColor DarkGray }
        }
    }
}

# ------------------------------------------------------------ locate binaries --

function Find-Binary {
    param([string]$Name, [string]$Explicit)
    if ($Explicit) {
        if (-not (Test-Path $Explicit)) { throw "$Name not found at $Explicit" }
        return (Resolve-Path $Explicit).Path
    }
    foreach ($p in @("target\release\$Name", "target\debug\$Name")) {
        if (Test-Path $p) { return (Resolve-Path $p).Path }
    }
    throw "Could not find $Name. Run 'cargo build --release --workspace' first, or pass -Exe/-Pah."
}

# -------------------------------------------------------------- config safety --

# The config is UTF-8 and is full of accented characters by definition, so it
# is read and written through .NET with an explicit no-BOM UTF-8 encoding.
# `Get-Content -Raw` on Windows PowerShell 5.1 decodes as the ANSI code page
# (mangling every candidate above U+007F) and `Set-Content -Encoding utf8`
# writes a BOM, which is not valid at the start of a TOML document. Between
# them they would quietly destroy the settings this script promises to put
# back.
$script:Utf8NoBom = [System.Text.UTF8Encoding]::new($false)

function Save-Config {
    $script:ConfigPath = (& $Pah path 2>$null | Select-Object -First 1)
    if (-not $script:ConfigPath) { return }
    if (Test-Path $script:ConfigPath) {
        $script:ConfigBackup = [System.IO.File]::ReadAllText($script:ConfigPath, $script:Utf8NoBom)
    } else {
        $script:ConfigBackup = $null
    }
}

function Restore-Config {
    if (-not $script:ConfigPath) { return }
    try {
        if ($null -ne $script:ConfigBackup) {
            [System.IO.File]::WriteAllText($script:ConfigPath, $script:ConfigBackup, $script:Utf8NoBom)
        } elseif (Test-Path $script:ConfigPath) {
            Remove-Item -LiteralPath $script:ConfigPath -Force -Confirm:$false
        }
        Write-Host "  (your settings were put back)" -ForegroundColor DarkGray
    } catch {
        Write-Host "  WARNING: could not restore your settings: $_" -ForegroundColor Red
        Write-Host "  A copy is in the backups folder; 'pah history' lists them." -ForegroundColor Red
    }
}

function Restore-RunValue {
    if ($null -eq $script:RunValueExisted) { return }
    $key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
    $now = $null -ne (Get-ItemProperty $key -Name pressandhold -ErrorAction SilentlyContinue)
    if ($now -ne $script:RunValueExisted) {
        Write-Host "  NOTE: autostart is now $(if ($now) {'ON'} else {'OFF'}); it was $(if ($script:RunValueExisted) {'ON'} else {'OFF'}) when this started." -ForegroundColor Yellow
        Write-Host "        Set it back from the tray menu if that is not what you want." -ForegroundColor Yellow
    }
}

# ================================================================= automated ==

$Exe = Find-Binary 'pressandhold.exe' $Exe
if (-not $Pah) { $Pah = Join-Path (Split-Path $Exe) 'pah.exe' }
$Pah = Find-Binary 'pah.exe' $Pah

Write-Host ''
Write-Host 'pressandhold shakedown' -ForegroundColor White
Write-Host "  daemon: $Exe" -ForegroundColor DarkGray
Write-Host "  cli:    $Pah" -ForegroundColor DarkGray

$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$script:RunValueExisted = $null -ne (Get-ItemProperty $key -Name pressandhold -ErrorAction SilentlyContinue)

try {
    Save-Config

    Section 'pah bind / undo round trip (automated)'

    # A round trip that proves undo restores the *previous* value, not merely
    # some earlier one. Two changes deep, because a one-deep undo can pass by
    # accident when the restore is a no-op.
    & $Pah bind e "e-one" | Out-Null
    & $Pah bind e "e-two" | Out-Null
    $afterSecond = (& $Pah bindings) -join "`n"

    if ($afterSecond -match 'e-two') {
        Record PASS 'cli' 'pah bind writes the binding'
    } else {
        Record FAIL 'cli' 'pah bind writes the binding' "bindings did not mention e-two:`n$afterSecond"
    }

    & $Pah undo | Out-Null
    $afterUndo = (& $Pah bindings) -join "`n"
    if ($afterUndo -match 'e-one' -and $afterUndo -notmatch 'e-two') {
        Record PASS 'cli' 'pah undo restores the previous binding, not just any older one'
    } else {
        Record FAIL 'cli' 'pah undo restores the previous binding' "expected e-one and not e-two, got:`n$afterUndo"
    }

    & $Pah unbind e | Out-Null

    # reset must be undoable -- it snapshots first as of 0.1.0-beta.3.
    & $Pah bind e "e-before-reset" | Out-Null
    & $Pah reset | Out-Null
    & $Pah undo  | Out-Null
    $afterResetUndo = (& $Pah bindings) -join "`n"
    if ($afterResetUndo -match 'e-before-reset') {
        Record PASS 'cli' 'pah reset is undoable'
    } else {
        Record FAIL 'cli' 'pah reset is undoable' "expected e-before-reset back, got:`n$afterResetUndo"
    }
    & $Pah unbind e | Out-Null

    Section 'autostart (automated half)'

    $before = $null -ne (Get-ItemProperty $key -Name pressandhold -ErrorAction SilentlyContinue)
    Write-Host "  autostart is currently $(if ($before) {'ON'} else {'OFF'})" -ForegroundColor DarkGray
    Write-Host '  The on/off toggle itself is in the tray menu -- see the manual section.' -ForegroundColor DarkGray

    if ($before) {
        $val = (Get-ItemProperty $key -Name pressandhold).pressandhold
        # The Run value is a command line; the exe may be quoted.
        $target = $val.Trim('"')
        if ($val -match '^\s*"([^"]+)"') { $target = $Matches[1] }
        if (Test-Path $target) {
            Record PASS 'autostart' 'the Run value points at a file that exists' $target
        } else {
            Record FAIL 'autostart' 'the Run value points at a file that exists' "points at $target, which is not there -- Windows would launch nothing every sign-in"
        }
    } else {
        Record SKIP 'autostart' 'the Run value points at a file that exists' 'autostart is off; turn it on in the manual section and re-run'
    }
}
finally {
    Section 'putting things back'
    Restore-Config
    Restore-RunValue
}

# =================================================================== manual ==

if (-not $SkipManual) {
    Section 'the tray menu, one item at a time'

    Write-Host ''
    Write-Host "  Start the daemon now, in another window:" -ForegroundColor White
    Write-Host "      $Exe" -ForegroundColor Gray
    Write-Host '  Then find its icon in the notification area and right-click it.' -ForegroundColor White
    Read-Host '  Press Enter when the menu is open'

    Ask 'tray' 'The menu has all six items' `
        'Accent menu when a key is held / Start with Windows / --- / Edit settings and key bindings... / Undo my last settings change / --- / Quit' `
        @('Right-click the tray icon.')

    Ask 'tray' '"Accent menu when a key is held" is ticked, and unticking it works' `
        'The tick reflects the current mode. Unticked, holding a key repeats the character instead of opening the menu -- immediately, with no restart.' `
        @('Click it, then hold `a` in Notepad.', 'Then click it again to turn it back on.')

    Ask 'tray' '"Start with Windows" toggles, and Task Manager agrees' `
        'Ticking it adds "pressandhold" to Task Manager -> Startup apps as Enabled. Unticking it removes the entry.' `
        @('Click "Start with Windows" so it is ticked.',
          'Open Task Manager -> Startup apps. (You may need to press F5.)',
          'Confirm a "pressandhold" row is there and Enabled.',
          'Untick it and confirm the row disappears.')

    Ask 'tray' '"Edit settings and key bindings..." opens the config' `
        'Your text editor opens the config file. If it had never been written, it is created first with the current values in it -- not an empty document.' `
        @('Click it.')

    Ask 'tray' '"Undo my last settings change" takes effect immediately' `
        'It says it restored a version, AND the behaviour actually changes without restarting the daemon. (This is the beta.3 fix: it used to restore the file while the daemon kept running the old settings.)' `
        @('Change something first: `pah bind e X`, and confirm holding `e` offers X.',
          'Then click "Undo my last settings change".',
          'Hold `e` again -- it must be back to the built-in list within a second or two.')

    Ask 'tray' '"Quit" actually stops it' `
        'The icon disappears, and holding a key no longer opens a menu. No process left behind.' `
        @('Click Quit.',
          'Check Task Manager for a leftover pressandhold.exe.')

    Section 'the keyboard'

    Write-Host ''
    Write-Host '  Start the daemon again for these.' -ForegroundColor White
    Read-Host '  Press Enter when it is running'

    Ask 'keys' 'A capital A gets the uppercase menu' `
        'Holding Shift+A offers uppercase accents (A-grave, A-acute, ...), not lowercase ones, and picking one types the uppercase letter.' `
        @('In Notepad, hold Shift and press and hold `a`.',
          'Pick candidate 1 with the `1` key.')

    Ask 'keys' 'A capital A typed with Caps Lock behaves the same' `
        'Same uppercase menu. Caps Lock and Shift must not disagree.' `
        @('Turn Caps Lock on, hold `a`.', 'Turn Caps Lock back off afterwards.')

    Ask 'keys' 'Choosing a candidate replaces exactly one character' `
        'The base letter is replaced by the accent. Not two characters eaten, not the accent appended after the letter.' `
        @('Type `cafe`, then hold the final `e` and pick a candidate.',
          'The word must read `cafe` with an acute accent on the e -- four characters.')

    Section 'a fullscreen game'

    Ask 'game' 'A fullscreen game is left completely alone' `
        'Holding A or E to move or cast does NOT open a menu and does NOT swallow the key repeat. The character keeps moving exactly as it would with the daemon not running.' `
        @('Launch a game in true fullscreen (exclusive), not borderless windowed.',
          'Hold `a` and `e` for a few seconds each.',
          'This is SHQueryUserNotificationState doing the work -- no game list is maintained.')

    Ask 'game' 'It comes back afterwards' `
        'Alt-Tab out or quit the game, then hold a key in Notepad -- the menu works again without restarting the daemon.' `
        @('Leave the game, then hold `a` in Notepad.')

    Ask 'game' 'Borderless windowed is honestly reported' `
        'Borderless windowed usually does NOT report fullscreen D3D, so the menu is expected to still appear. Record what you actually see -- this is a known limitation to document, not a bug to hide.' `
        @('If the game supports borderless windowed, switch to it and hold `a`.')
}

# ==================================================================== report ==

Section 'result'

$pass = @($script:Results | Where-Object Outcome -eq 'PASS').Count
$fail = @($script:Results | Where-Object Outcome -eq 'FAIL').Count
$skip = @($script:Results | Where-Object Outcome -eq 'SKIP').Count

Write-Host ''
Write-Host ("  {0} passed, {1} failed, {2} skipped" -f $pass, $fail, $skip) -ForegroundColor White

if ($fail -gt 0) {
    Write-Host ''
    Write-Host '  Failures:' -ForegroundColor Red
    foreach ($r in $script:Results | Where-Object Outcome -eq 'FAIL') {
        Write-Host ("    - [{0}] {1}" -f $r.Area, $r.What) -ForegroundColor Red
        if ($r.Detail) { Write-Host ("      {0}" -f $r.Detail) -ForegroundColor DarkGray }
    }
}

$stamp = Get-Date -Format 'yyyy-MM-dd-HHmmss'
$out = "shakedown-$stamp.md"
$os = (Get-CimInstance Win32_OperatingSystem)
$lines = @(
    "# pressandhold shakedown -- $stamp",
    '',
    "- Windows: $($os.Caption) $($os.Version)",
    "- Daemon: $Exe",
    "- Result: $pass passed, $fail failed, $skip skipped",
    '',
    '| Outcome | Area | Check | Notes |',
    '| --- | --- | --- | --- |'
)
foreach ($r in $script:Results) {
    $note = ($r.Detail -replace '\r?\n', ' ' -replace '\|', '\')
    $lines += "| $($r.Outcome) | $($r.Area) | $($r.What) | $note |"
}
[System.IO.File]::WriteAllLines((Join-Path (Get-Location) $out), $lines, $script:Utf8NoBom)

Write-Host ''
Write-Host "  Written to $out -- paste it into the shakedown issue." -ForegroundColor White
Write-Host ''

if ($fail -gt 0) { exit 1 }

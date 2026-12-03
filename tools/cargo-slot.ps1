# Runs cargo with its arguments once one of a few machine-wide build slots is free, so the worktrees' builds queue
# instead of all compiling at once and running the machine out of memory or CPU. A slot is a lock file held open while
# cargo runs; Windows closes it when the process ends, so a killed run never keeps its slot.
#   powershell -NoProfile -File tools/cargo-slot.ps1 run --profile trace -p mvs-sim-trace --bin sim-trace -- ...
# PowerShell drops a bare `--` from a script's arguments: write `__` for it (`clippy -p mvs-sim __ -D warnings`).
# Only the bare one: a flag such as `--profile trace` passes as it is written.
# The user works on this machine while agents build: never the whole CPU. The slots and jobs are sized from the
# logical processors so that all slots together use at most about half of them, and cargo with everything it starts
# (rustc, the test binaries, sim-trace, the exe) runs at Idle priority, so the desktop always comes first.
# MVS_CARGO_SLOTS sets the number of slots, MVS_CARGO_JOBS the jobs each build may use (and the test threads).
# MVS_CARGO_FOREGROUND=1 is the user's own build, which they wait on (play.bat): all the logical
# processors at normal priority, still in a slot so it never runs beside two other builds.
# The runs get their slots in the order they came, the user's own ahead of the rest. MVS_CARGO_LIMIT=<seconds> ends a
# run that takes longer, with exit code 124. It counts from when the run has its slot, where a `timeout` around this
# script counts the wait too and can end a run that never started.
$ErrorActionPreference = 'Stop'
$limit = if ($env:MVS_CARGO_LIMIT) { [int]$env:MVS_CARGO_LIMIT } else { 0 }
$cpus = [Environment]::ProcessorCount
$foreground = $env:MVS_CARGO_FOREGROUND -eq '1'
$slots = if ($env:MVS_CARGO_SLOTS) { [int]$env:MVS_CARGO_SLOTS } else { 2 }
$jobs = if ($env:MVS_CARGO_JOBS) { [int]$env:MVS_CARGO_JOBS }
    elseif ($foreground) { $cpus }
    else { [Math]::Max(1, [Math]::Floor($cpus / (2 * $slots))) }
$dir = Join-Path $env:LOCALAPPDATA 'mvs-cargo-slots'
New-Item -ItemType Directory -Force $dir | Out-Null

# Idle priority class: inherited by every process cargo starts (Windows passes Idle and BelowNormal on to children).
if (-not $foreground) {
    (Get-Process -Id $PID).PriorityClass = [System.Diagnostics.ProcessPriorityClass]::Idle
}

# The line: a ticket file per waiting run, named by its place (the user's own builds first, then the time it came) and
# held open while it waits. Windows deletes it when the run ends, so a killed run leaves the line.
$line = Join-Path $dir 'line'
New-Item -ItemType Directory -Force $line | Out-Null
$name = '{0}-{1:D20}-{2}' -f $(if ($foreground) { 0 } else { 1 }), [DateTime]::UtcNow.Ticks, $PID
$ticket = New-Object System.IO.FileStream((Join-Path $line $name), [System.IO.FileMode]::CreateNew,
    [System.IO.FileAccess]::ReadWrite, [System.IO.FileShare]::None, 1, [System.IO.FileOptions]::DeleteOnClose)

function Test-First {
    foreach ($other in [System.IO.Directory]::GetFiles($line)) {
        if ([string]::CompareOrdinal([System.IO.Path]::GetFileName($other), $name) -ge 0) { continue }
        # A ticket that can be deleted is no one's (the PC went down); a held one cannot.
        try { [System.IO.File]::Delete($other) } catch { return $false }
    }
    return $true
}

$held = $null
$waited = $false
try {
    while ($null -eq $held) {
        if (Test-First) {
            for ($i = 0; $i -lt $slots -and $null -eq $held; $i++) {
                try {
                    $held = [System.IO.File]::Open((Join-Path $dir "slot$i.lock"), 'OpenOrCreate', 'ReadWrite', 'None')
                } catch [System.IO.IOException] { }
            }
        }
        if ($null -eq $held) {
            if (-not $waited) {
                [Console]::Error.WriteLine("cargo-slot: waiting in line for one of $slots slots")
                $waited = $true
            }
            Start-Sleep -Milliseconds 500
        }
    }
} finally {
    $ticket.Dispose()
}
$watch = $null
try {
    $env:CARGO_BUILD_JOBS = "$jobs"
    $env:RUST_TEST_THREADS = "$jobs"
    # sim-trace and other tools that size their own pool read this (see testing.md)
    $env:MVS_MAX_THREADS = "$jobs"
    $cargoArgs = @($args | ForEach-Object { if ($_ -eq '__') { '--' } else { $_ } })
    $over = [hashtable]::Synchronized(@{ hit = $false })
    if ($limit -gt 0) {
        # Ends this run's own cargo, with all it started, once the limit is up.
        $watch = [PowerShell]::Create().AddScript({
            param($me, $limit, $over)
            Start-Sleep -Seconds $limit
            $over.hit = $true
            Get-CimInstance Win32_Process -Filter "ParentProcessId = $me AND Name = 'cargo.exe'" |
                ForEach-Object { & taskkill.exe /T /F /PID $_.ProcessId | Out-Null }
        }).AddArgument($PID).AddArgument($limit).AddArgument($over)
        $null = $watch.BeginInvoke()
    }
    & cargo @cargoArgs
    $code = $LASTEXITCODE
    if ($over.hit) {
        [Console]::Error.WriteLine("cargo-slot: ended at its limit, $limit s after it got its slot")
        $code = 124
    }
} finally {
    if ($watch) { $watch.Stop() }
    $held.Dispose()
}
exit $code

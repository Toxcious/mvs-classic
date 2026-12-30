# Runs cargo with its arguments once one of a few machine-wide build slots is free, so the worktrees' builds queue
# instead of all compiling at once and running the machine out of memory or CPU. A slot is a lock file held open while
# cargo runs; Windows closes it when the process ends, so a killed run never keeps its slot.
#   powershell -NoProfile -File tools/cargo-slot.ps1 run --profile trace -p mvs-sim-trace --bin sim-trace -- ...
# PowerShell drops a bare `--` from a script's arguments: write `__` for it (`clippy -p mvs-sim __ -D warnings`).
# Only the bare one: a flag such as `--profile trace` passes as it is written.
# The user works on this machine while agents build: never the whole CPU. The slots and jobs are sized from the
# logical processors. Agent jobs share at most 75% of them, at BelowNormal priority. A lone build can take every free
# slot. For two concurrent checks on 16 processors set MVS_CARGO_JOBS=6 for each. The queue skips a busy profile
# so another profile or worktree can run. Use MVS_CARGO_SLOTS to change the slot count consistently.
# MVS_TRACE_STORE=1 verifies the main store and baseline before a replay. It selects them only for this invocation.
# --replay-all builds without custom fighter support. Add --custom-fighters for the game's default build.
# MVS_CARGO_FOREGROUND=1 is the user's own build, which they wait on (play.bat): all the logical
# processors at normal priority, still in a slot so it never runs beside two other builds.
# The runs get their slots in the order they came, the user's own ahead of the rest. MVS_CARGO_LIMIT=<seconds> ends a
# run that takes longer, with exit code 124. It counts from when the run has its slot, where a `timeout` around this
# script counts the wait too and can end a run that never started.
# It says so when the tree's target/ is over budget (measured at most every ten minutes): tools/disk.ps1 cleans it.
$ErrorActionPreference = 'Stop'
$limit = if ($env:MVS_CARGO_LIMIT) { [int]$env:MVS_CARGO_LIMIT } else { 0 }
# SDL3 builds with CMake. Build Tools can bundle it even without the Visual Studio IDE or a PATH entry.
if (-not $env:CMAKE -and -not (Get-Command cmake.exe -ErrorAction SilentlyContinue)) {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (Test-Path -LiteralPath $vswhere) {
        $bundled = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 `
            Microsoft.VisualStudio.Component.VC.CMake.Project -find 'Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe'
        if ($bundled) {
            $env:CMAKE = $bundled
            # The bundled CMake may predate another installed compiler. Use its own default VS generator.
            if (-not $env:CMAKE_GENERATOR) {
                $default = & $bundled --help | Select-String '^\* (Visual Studio [0-9]+ [0-9]+)\s+='
                if ($default) { $env:CMAKE_GENERATOR = $default.Matches[0].Groups[1].Value }
            }
        }
    }
}
$timer = [Diagnostics.Stopwatch]::StartNew()
$process = Get-Process -Id $PID
$cpus = [Environment]::ProcessorCount
$foreground = $env:MVS_CARGO_FOREGROUND -eq '1'
$slots = if ($env:MVS_CARGO_SLOTS) { [int]$env:MVS_CARGO_SLOTS } else { 2 }
$jobs = if ($env:MVS_CARGO_JOBS) { [int]$env:MVS_CARGO_JOBS } else { $cpus }
if ($slots -lt 1 -or $jobs -lt 1) { throw 'Slots and jobs must be positive.' }
$cargoArgs = @($args | ForEach-Object { if ($_ -eq '__') { '--' } else { $_ } })
# The dev alias builds its own executable in the workspace's trace profile. A nested Cargo override
# would change the lock key while leaving that executable in its original target.
if ($cargoArgs[0] -eq 'dev') {
    foreach ($arg in $cargoArgs) {
        if ($arg -eq '--') { break }
        $flag = ($arg -split '=', 2)[0]
        if ($flag -in '--target-dir','--manifest-path','--profile','--release','-r') {
            throw "cargo-slot: dev does not support $flag. Pass the Cargo command directly to tools/cargo-slot.ps1."
        }
    }
}
# A replay can outlast the build by minutes. Copy the executable before giving
# up the profile lock so the next build may link while the matches are running.
$replay = $cargoArgs[0] -eq '--replay-all'
$copy = $null
if ($replay) {
    if ($cargoArgs.Count -gt 2 -or ($cargoArgs.Count -eq 2 -and $cargoArgs[1] -ne '--custom-fighters')) {
        throw 'Usage: tools/cargo-slot.ps1 --replay-all [--custom-fighters]'
    }
    $custom = $cargoArgs.Count -eq 2
    $support = if ($custom) { 'compiled in' } else { 'compiled out' }
    [Console]::Error.WriteLine("cargo-slot: full replay with custom fighter support $support")
    $cargoArgs = @('build','--profile','trace','--offline','--locked','-p','mvs-sim-trace','--bin','sim-trace',
        '--message-format=json-render-diagnostics')
    if ($custom) { $cargoArgs += @('--features', 'custom-fighters') }
    else { $cargoArgs += '--no-default-features' }
}
if ($replay -or $env:MVS_TRACE_STORE -eq '1') {
    $helper = Join-Path $PSScriptRoot 'trace-store.ps1'
    if (-not (Test-Path -LiteralPath $helper -PathType Leaf)) {
        throw ('MVS_TRACE_STORE and --replay-all need tools/trace-store.ps1. Unset MVS_TRACE_STORE. ' +
            'With your own baseline, dev trace --all checks the default build with custom fighter support.')
    }
    . $helper
    Set-TraceStore
}
$dir = Join-Path $env:LOCALAPPDATA 'mvs-cargo-slots'
New-Item -ItemType Directory -Force $dir | Out-Null

if (-not $foreground) {
    $process.PriorityClass = 'BelowNormal'
    $allowed = $process.ProcessorAffinity.ToInt64()
    $bits = @(for ($n = 0; $n -lt [IntPtr]::Size * 8; $n++) {
        $bit = [long]1 -shl $n
        if ($allowed -band $bit) { $bit }
    })
    $budget = [int][Math]::Max(1, [Math]::Floor(0.75 * $bits.Count))
    $slots = [Math]::Min($slots, $budget)
    $jobs = [Math]::Min($jobs, $budget)
}

# Cargo serializes builds in one target/profile. Hold that lock through the test or run too, since Windows
# cannot replace a running executable. Commands without a build (fmt, metadata) need no profile lock.
function Get-BuildProfile {
    if ($cargoArgs[0] -notin 'build','b','test','t','run','r','bench','check','c','clippy','rustc','dev') { return }
    $profile = if ($cargoArgs[0] -eq 'dev') { 'trace' } elseif ($cargoArgs[0] -eq 'bench') { 'release' } else { 'debug' }
    $root = $top
    $target = $env:CARGO_TARGET_DIR
    for ($i = 1; $i -lt $cargoArgs.Count -and $cargoArgs[$i] -ne '--'; $i++) {
        $arg = $cargoArgs[$i]
        if ($arg -eq '--manifest-path' -or $arg -like '--manifest-path=*') {
            $manifest = if ($arg -eq '--manifest-path') { $cargoArgs[++$i] } else { $arg.Substring(16) }
            $root = Split-Path -Parent (Resolve-Path -LiteralPath $manifest).Path
            $tree = git -C $root rev-parse --show-toplevel 2>$null
            if ($tree) { $root = $tree }
        }
        elseif ($arg -in '--release','-r') { $profile = 'release' }
        elseif ($arg -eq '--profile') { $profile = $cargoArgs[++$i] }
        elseif ($arg -like '--profile=*') { $profile = $arg.Substring(10) }
        elseif ($arg -eq '--target-dir') { $target = $cargoArgs[++$i] }
        elseif ($arg -like '--target-dir=*') { $target = $arg.Substring(13) }
    }
    if ($profile -in 'dev','test') { $profile = 'debug' }
    if ($profile -eq 'bench') { $profile = 'release' }
    if (-not $root) { $root = (Get-Location).Path }
    if (-not $target) { $target = Join-Path $root 'target' }
    $path = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($target)
    $key = (Join-Path $path $profile) -replace '[^A-Za-z0-9]', '_'
    # A caller in an older checkout may use this wrapper with a dev tool that still runs the release importer.
    if ($cargoArgs[0] -eq 'dev' -and $cargoArgs[1] -in 'setup','import','store') {
        $profile += '+release'
        $key += '+release'
    }
    return @{ Name = $profile; Key = $key }
}

function Get-BuildKeys($key) {
    if ($key -match '^(.*)_trace\+release$') {
        "$($Matches[1])_trace", "$($Matches[1])_release"
    } else { $key }
}

function Open-BuildLock($keys) {
    # Only the queue ticket combines profiles. Take both ordinary locks or keep neither.
    $locks = @()
    try {
        foreach ($k in $keys) {
            $locks += [IO.File]::Open((Join-Path $dir "build-$k.lock"), 'OpenOrCreate', 'ReadWrite', 'None')
        }
        return $locks
    } catch {
        foreach ($lock in $locks) { $lock.Dispose() }
        $cause = $_.Exception.GetBaseException()
        if ($cause -isnot [IO.IOException] -or ($cause.HResult -band 65535) -ne 32) { throw }
    }
}

# Resolve the checkout and its Git lock once. A public checkout without the pool scripts needs neither.
$disk = Join-Path $PSScriptRoot 'disk.ps1'
$roots = if (Test-Path -LiteralPath $disk) {
    @(git rev-parse --path-format=absolute --show-toplevel --git-common-dir --absolute-git-dir 2>$null)
}
$top = if ($roots.Count -eq 3) { [IO.Path]::GetFullPath($roots[0]) }

# The size of this tree's target/, kept in a file for ten minutes. Only a warning: a clean in the middle of someone's
# work would take the exes they are comparing. Nothing here may stop the build.
try {
    if ($top) {
        $sizeFile = Join-Path $dir ('size-' + ($top -replace '[^A-Za-z0-9]', '_') + '.txt')
        if (-not (Test-Path $sizeFile) -or (Get-Item $sizeFile).LastWriteTime -lt (Get-Date).AddMinutes(-10)) {
            $size = & powershell -NoProfile -File $disk -SizeOf (Join-Path $top 'target')
            [System.IO.File]::WriteAllText($sizeFile, "$size")
        }
        $gb = [int][System.IO.File]::ReadAllText($sizeFile)
        $budget = if ((Join-Path $top '.git') -eq [IO.Path]::GetFullPath($roots[1])) { 25 } else { 15 }
        if ($gb -gt $budget) {
            [Console]::Error.WriteLine("cargo-slot: $top\target holds $gb GiB (goal $budget). Review at close-out: powershell -NoProfile -File $disk -Overview")
        }
    }
} catch { [Console]::Error.WriteLine("cargo-slot: could not measure target/: $_") }

# Keep interactive trace builds incremental. Instrumented coverage has its own output and receipt.
if ($top -and $env:CARGO_TARGET_DIR -and $env:RUSTFLAGS -eq '-C instrument-coverage' -and
    -not $env:CARGO_PROFILE_TRACE_INCREMENTAL -and
    [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR) -eq (Join-Path $top 'target\coverage')) {
    $env:CARGO_PROFILE_TRACE_INCREMENTAL = 'false'
}
$build = Get-BuildProfile
$profileKey = $build.Key
$profileKeys = @(Get-BuildKeys $profileKey)
$mode = if ($profileKey) { "profile $($build.Name)" } else { 'no profile lock' }
$profileLock = $null
# The line: a ticket file per waiting run, named by its place (the user's own builds first, then the time it came) and
# held open while it waits. Windows deletes it when the run ends, so a killed run leaves the line.
$line = Join-Path $dir 'line'
New-Item -ItemType Directory -Force $line | Out-Null
$name = '{0}-{1:D20}-{2}' -f $(if ($foreground) { 0 } else { 1 }), [DateTime]::UtcNow.Ticks, $PID
if ($profileKey) { $name += "-$profileKey" }
$ticket = New-Object System.IO.FileStream((Join-Path $line $name), [System.IO.FileMode]::CreateNew,
    [System.IO.FileAccess]::ReadWrite, [System.IO.FileShare]::None, 1, [System.IO.FileOptions]::DeleteOnClose)

# Before admission check tickets ahead of us. Before taking a second slot look for any other
# build that could use it. Both scans use the same foreground-first order and ignore stale tickets.
function Test-QueuedBuild([switch]$Ahead) {
    $files = [IO.Directory]::GetFiles($line)
    [Array]::Sort($files, [StringComparer]::Ordinal)
    $reserved = @{}
    foreach ($other in $files) {
        $leaf = [IO.Path]::GetFileName($other)
        if ($Ahead -and [string]::CompareOrdinal($leaf, $name) -ge 0) { break }
        if ($leaf -eq $name) { continue }
        # A ticket that can be deleted is no one's (the PC went down). A waiter holds its file open.
        try { [IO.File]::Delete($other); continue } catch {}
        $key = ($leaf -split '-', 4)[3]
        if (-not $key) { return $true }
        $keys = @(Get-BuildKeys $key)
        # A shared profile always gives the earlier ticket priority, even if it is busy at this
        # instant. A replay releases its profile after linking, so leave a slot for a follower too.
        if ($Ahead -or $replay) {
            foreach ($k in $keys) {
                if ($k -in $profileKeys) { return $true }
            }
        }
        if ($reserved[$key] -or $key -eq $profileKey) { continue }
        $probe = Open-BuildLock $keys
        if ($probe) { $probe.Dispose(); return $true }
        # Alternating trace and release builds could keep a request for both waiting forever.
        # Reserve its turn in this scan only. Unrelated targets still pass it and its followers.
        if ($keys.Count -gt 1) {
            foreach ($k in $keys) { $reserved[$k] = $true }
        }
    }
    return $false
}

$held = @()
$queued = $timer.ElapsedMilliseconds
$waited = $false
$waitMs = @{ ticket = 0L; profile = 0L; slots = 0L }
$heartbeat = 30000
$mask = [long]0
$taken = 0
$treeJob = $null
try {
    # Keep one handle from before the handoff check to the end of the command. The queue ticket
    # goes away at admission and some jobs (fmt, a replay after linking) have no profile lock.
    if ($top -and $roots[1] -ne $roots[2]) {
        $treeKey = (Join-Path $top 'target') -replace '[^A-Za-z0-9]', '_'
        $treeJob = [IO.FileStream]::new((Join-Path $dir "tree-${treeKey}_$PID.lock"), [IO.FileMode]::CreateNew,
            [IO.FileAccess]::ReadWrite, [IO.FileShare]::None, 1, [IO.FileOptions]::DeleteOnClose)
        $pool = Join-Path $roots[1] 'mvs-worktree.lock'
        while ([IO.File]::Exists($pool)) {
            if ($timer.ElapsedMilliseconds - $queued -gt 15000) { throw 'Worktree pool is busy. Retry the build.' }
            Start-Sleep -Milliseconds 100
        }
        $lock = Join-Path $roots[2] 'locked'
        if ([IO.File]::Exists($lock) -and [IO.File]::ReadAllText($lock).StartsWith('mvs-cache wt')) {
            throw 'This worktree was released. Take it on a new branch before building.'
        }
    }
    while (-not $held.Count) {
        # Charge each unsuccessful poll and its sleep to the first gate that blocked this run.
        $poll = $timer.ElapsedMilliseconds
        $reason = 'ticket'
        $ready = -not (Test-QueuedBuild -Ahead)
        if ($ready -and $profileKey) {
            $reason = 'profile'
            $profileLock = Open-BuildLock $profileKeys
            $ready = $null -ne $profileLock
        }
        if ($ready) {
            $reason = 'slots'
            for ($i = 0; $i -lt $slots; $i++) {
                try {
                    $held += [IO.File]::Open((Join-Path $dir "slot$i.lock"), 'OpenOrCreate', 'ReadWrite', 'None')
                } catch [IO.IOException] {
                    if (($_.Exception.HResult -band 65535) -ne 32) { throw }
                    continue
                }
                if ($foreground) { break }
                # Each slot owns a disjoint range, even if the budget does not divide evenly.
                $first = [int][Math]::Floor($i * $budget / $slots)
                $end = [int][Math]::Floor(($i + 1) * $budget / $slots)
                for ($n = $first; $n -lt $end -and $taken -lt $jobs; $n++) {
                    $mask = $mask -bor $bits[$n]
                    $taken++
                }
                if ($taken -eq $jobs -or (Test-QueuedBuild)) { break }
            }
        }
        if (-not $held.Count) {
            if ($profileLock) { $profileLock.Dispose(); $profileLock = $null }
            if (-not $waited) {
                [Console]::Error.WriteLine("cargo-slot: waiting for a slot and a free build profile ($profileKey)")
                $waited = $true
            }
            $elapsed = $timer.ElapsedMilliseconds - $queued
            if ($elapsed -ge $heartbeat) {
                [Console]::Error.WriteLine("cargo-slot: still waiting after $elapsed ms ($reason)")
                $heartbeat = $elapsed + 30000
            }
            Start-Sleep -Milliseconds 200
            $waitMs[$reason] += $timer.ElapsedMilliseconds - $poll
        }
    }
} catch {
    if ($treeJob) { $treeJob.Dispose() }
    throw
} finally {
    $ticket.Dispose()
}
$watch = $null
try {
    if (-not $foreground) {
        $jobs = $taken
        $process.ProcessorAffinity = [IntPtr]$mask
    }
    $ready = $timer.ElapsedMilliseconds
    $queue = $ready - $queued
    [Console]::Error.WriteLine("cargo-slot: $mode, $jobs jobs, $($held.Count)/$slots slots, ready after $ready ms (queue $queue ms)")
    $overhead = $queue - $waitMs.ticket - $waitMs.profile - $waitMs.slots
    [Console]::Error.WriteLine(('cargo-slot: queue breakdown: ticket {0} ms, profile {1} ms, slots {2} ms, overhead {3} ms' -f
        $waitMs.ticket, $waitMs.profile, $waitMs.slots, $overhead))
    $timer.Restart()
    $env:CARGO_BUILD_JOBS = "$jobs"
    $env:RUST_TEST_THREADS = "$jobs"
    # sim-trace and other tools that size their own pool read this (see testing.md)
    $env:MVS_MAX_THREADS = "$jobs"
    $over = [hashtable]::Synchronized(@{ hit = $false })
    if ($limit -gt 0) {
        # Ends this run's own cargo, with all it started, once the limit is up.
        $watch = [PowerShell]::Create().AddScript({
            param($me, $limit, $over)
            Start-Sleep -Seconds $limit
            $over.hit = $true
            Get-CimInstance Win32_Process -Filter "ParentProcessId = $me AND (Name = 'cargo.exe' OR Name LIKE 'mvs-replay-%.exe')" |
                ForEach-Object { & taskkill.exe /T /F /PID $_.ProcessId | Out-Null }
        }).AddArgument($PID).AddArgument($limit).AddArgument($over)
        $null = $watch.BeginInvoke()
    }
    if ($replay) {
        # Use the path Cargo just built, including any configured target triple.
        $executables = @(& cargo @cargoArgs | ForEach-Object {
            $message = $_ | ConvertFrom-Json
            if ($message.reason -eq 'compiler-artifact' -and $message.target.name -eq 'sim-trace' -and $message.executable) {
                $message.executable
            }
        })
    } else {
        & cargo @cargoArgs
    }
    $code = $LASTEXITCODE
    if ($replay -and $code -eq 0 -and -not $over.hit) {
        if ($executables.Count -ne 1) { throw 'Expected one sim-trace executable from Cargo.' }
        $scratch = Join-Path $top '.scratch'
        New-Item -ItemType Directory -Force $scratch | Out-Null
        $path = Join-Path $scratch ("mvs-replay-" + [guid]::NewGuid().ToString('N') + '.exe')
        [IO.File]::Copy($executables[0], $path)
        $copy = $path
        $profileLock.Dispose()
        $profileLock = $null
        [Console]::Error.WriteLine("cargo-slot: built replay in $($timer.ElapsedMilliseconds) ms")
        $timer.Restart()
        if (-not $over.hit) {
            & $copy --all
            $code = $LASTEXITCODE
        }
    }
    if ($over.hit) {
        [Console]::Error.WriteLine("cargo-slot: ended at its limit, $limit s after it got its slot")
        $code = 124
    }
} finally {
    if ($watch) { $watch.Stop() }
    foreach ($handle in $held) { $handle.Dispose() }
    if ($profileLock) { $profileLock.Dispose() }
    if ($treeJob) { $treeJob.Dispose() }
    if ($copy) {
        [Console]::Error.WriteLine("cargo-slot: replay ran for $($timer.ElapsedMilliseconds) ms")
        [IO.File]::Delete($copy)
    } else {
        [Console]::Error.WriteLine("cargo-slot: cargo ran for $($timer.ElapsedMilliseconds) ms")
    }
}
exit $code

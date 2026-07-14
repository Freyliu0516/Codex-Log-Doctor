param(
    [string]$RepositoryRoot = (Split-Path -Parent $PSScriptRoot),
    [string]$CodexRoot = (Join-Path (Split-Path -Parent (Split-Path -Parent $PSScriptRoot)) 'codex-github'),
    [switch]$IncludeUpstream
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$RepositoryRoot = (Resolve-Path -LiteralPath $RepositoryRoot).Path
$CodexRoot = (Resolve-Path -LiteralPath $CodexRoot).Path
$EvidenceRoot = Join-Path $RepositoryRoot 'docs\verification\evidence\windows-x86_64'
$LogRoot = Join-Path $EvidenceRoot 'logs'
New-Item -ItemType Directory -Force -Path $LogRoot | Out-Null

$toolchain = '1.95.0-x86_64-pc-windows-gnu'
$cargo = Join-Path $env:USERPROFILE ".rustup\toolchains\$toolchain\bin\cargo.exe"
$rustc = Join-Path $env:USERPROFILE ".rustup\toolchains\$toolchain\bin\rustc.exe"
$mingw = Join-Path (Split-Path -Parent $RepositoryRoot) '.toolchains\winlibs\mingw64\bin'
if (-not (Test-Path -LiteralPath $cargo) -or -not (Test-Path -LiteralPath $rustc)) {
    throw "Rust toolchain $toolchain is not installed"
}
if (Test-Path -LiteralPath $mingw) {
    $env:PATH = "$mingw;$env:PATH"
}

function ConvertTo-SanitizedLine {
    param([string]$Line)
    $value = $Line.Replace($RepositoryRoot, '$REPO')
    $value = $value.Replace($CodexRoot, '$CODEX_SOURCE')
    if ($env:USERPROFILE) {
        $value = $value.Replace($env:USERPROFILE, '$HOME')
    }
    return $value
}

function Invoke-Logged {
    param(
        [string]$Name,
        [string]$WorkingDirectory,
        [string]$FilePath,
        [string[]]$Arguments
    )

    $started = [DateTimeOffset]::UtcNow
    Push-Location -LiteralPath $WorkingDirectory
    $previousErrorAction = $ErrorActionPreference
    try {
        $ErrorActionPreference = 'Continue'
        $output = @(& $FilePath @Arguments 2>&1 | ForEach-Object { "$_" })
        $exitCode = $LASTEXITCODE
    }
    finally {
        $ErrorActionPreference = $previousErrorAction
        Pop-Location
    }
    $ended = [DateTimeOffset]::UtcNow

    $lines = @(
        "name=$Name",
        "started_at=$($started.ToString('o'))",
        "ended_at=$($ended.ToString('o'))",
        "exit_code=$exitCode",
        "working_directory=`$REPO",
        "command=$([IO.Path]::GetFileName($FilePath)) $($Arguments -join ' ')",
        '--- output ---'
    )
    $lines += $output | ForEach-Object { ConvertTo-SanitizedLine $_ }
    [IO.File]::WriteAllLines((Join-Path $LogRoot "$Name.log"), $lines, [Text.UTF8Encoding]::new($false))

    if ($exitCode -ne 0) {
        throw "$Name failed with exit code $exitCode"
    }
}

$runStarted = [DateTimeOffset]::UtcNow

Invoke-Logged 'doctor-fmt' $RepositoryRoot $cargo @('fmt', '--all', '--', '--check')
Invoke-Logged 'doctor-clippy' $RepositoryRoot $cargo @('clippy', '--workspace', '--all-targets', '--locked', '--', '-D', 'warnings')
Invoke-Logged 'doctor-tests' $RepositoryRoot $cargo @('test', '--workspace', '--all-targets', '--locked', '--no-fail-fast')
Invoke-Logged 'doctor-release-build' $RepositoryRoot $cargo @('build', '--workspace', '--release', '--locked')

$benchmark = Join-Path $RepositoryRoot 'target\release\codex-log-bench.exe'
$benchmarkStarted = [DateTimeOffset]::UtcNow
$previousErrorAction = $ErrorActionPreference
$ErrorActionPreference = 'Continue'
$benchmarkOutput = @(& $benchmark --scenario all 2>&1 | ForEach-Object { "$_" })
$benchmarkExit = $LASTEXITCODE
$ErrorActionPreference = $previousErrorAction
$benchmarkEnded = [DateTimeOffset]::UtcNow
[IO.File]::WriteAllLines(
    (Join-Path $EvidenceRoot 'b01-b18.jsonl'),
    ($benchmarkOutput | ForEach-Object { ConvertTo-SanitizedLine $_ }),
    [Text.UTF8Encoding]::new($false)
)
[IO.File]::WriteAllLines(
    (Join-Path $LogRoot 'doctor-benchmarks.log'),
    @(
        'name=doctor-benchmarks',
        "started_at=$($benchmarkStarted.ToString('o'))",
        "ended_at=$($benchmarkEnded.ToString('o'))",
        "exit_code=$benchmarkExit",
        'command=codex-log-bench.exe --scenario all',
        'structured_output=../b01-b18.jsonl'
    ),
    [Text.UTF8Encoding]::new($false)
)
if ($benchmarkExit -ne 0) {
    throw "doctor-benchmarks failed with exit code $benchmarkExit"
}

if ($IncludeUpstream) {
    $codexRust = Join-Path $CodexRoot 'codex-rs'
    Invoke-Logged 'upstream-codex-state-tests' $codexRust $cargo @('test', '-p', 'codex-state', '--locked', '--no-fail-fast')
    Invoke-Logged 'upstream-persistence-regression' $codexRust $cargo @('test', '-p', 'codex-state', 'sqlite_sink_drops_low_level_opentelemetry_sdk_logs', '--locked')
    Invoke-Logged 'upstream-codex-state-clippy' $codexRust $cargo @('clippy', '-p', 'codex-state', '--all-targets', '--no-deps', '--locked', '--', '-D', 'warnings')
}

$binaryNames = @('codex-log-doctor.exe', 'codex-log-agent.exe', 'codex-log-bench.exe')
$binaryRecords = foreach ($name in $binaryNames) {
    $path = Join-Path $RepositoryRoot "target\release\$name"
    $item = Get-Item -LiteralPath $path
    [ordered]@{
        name = $name
        bytes = $item.Length
        sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash
    }
}

$logDoctorCommit = $null
try {
    $candidate = (& git -C $RepositoryRoot rev-parse HEAD 2>$null).Trim()
    if ($LASTEXITCODE -eq 0) { $logDoctorCommit = $candidate }
} catch {}

$codexCommit = (& git -C $CodexRoot rev-parse HEAD).Trim()
$runEnded = [DateTimeOffset]::UtcNow
$metadata = [ordered]@{
    schema_version = 1
    release = '1.0.0'
    started_at = $runStarted.ToString('o')
    ended_at = $runEnded.ToString('o')
    operating_system = [Environment]::OSVersion.VersionString
    architecture = [Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString().ToLowerInvariant()
    build_profile = 'release'
    rust = (& $rustc --version).Trim()
    cargo = (& $cargo --version).Trim()
    cargo_lock_sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $RepositoryRoot 'Cargo.lock')).Hash
    log_doctor_commit = $logDoctorCommit
    codex_base_commit = $codexCommit
    codex_patch_commit = $null
    public_evidence_complete = $false
    binaries = @($binaryRecords)
}
$metadata | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $EvidenceRoot 'run-metadata.json') -Encoding UTF8

Write-Output "Verification capture completed: $EvidenceRoot"
Write-Output "Started: $($runStarted.ToString('o'))"
Write-Output "Ended:   $($runEnded.ToString('o'))"

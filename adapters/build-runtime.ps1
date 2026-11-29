# Build a runtime in a disposable checkout of the upstream commit in the preset.
[CmdletBinding(DefaultParameterSetName = 'Build')]
param(
    [Parameter(Mandatory)][ValidateSet('scarlettport', 'victory-nvidia')][string]$Runtime,
    [Parameter(Mandatory)][string]$Checkout,
    [Parameter(Mandatory, ParameterSetName = 'Build')][string]$OutputDirectory,
    [Parameter(Mandatory, ParameterSetName = 'Check')][switch]$CheckOnly,
    [switch]$Offline
)

$ErrorActionPreference = 'Stop'
$palmhook = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$checkoutPath = (Resolve-Path -LiteralPath $Checkout).Path
$preset = (Get-Content -Raw (Join-Path $palmhook 'installer/runtime-presets.json') | ConvertFrom-Json).$Runtime
$patchPath = Join-Path $palmhook $preset.adapter
$target = 'x86_64-pc-windows-msvc'
if (!$CheckOnly) {
    $OutputDirectory = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
}

$upstreamCommit = git -C $checkoutPath rev-parse HEAD
if ($LASTEXITCODE -ne 0 -or $upstreamCommit -ne $preset.upstream_commit) {
    throw "Expected $Runtime at $($preset.upstream_commit)."
}
$runtimeChanges = git -C $checkoutPath status --porcelain
if ($LASTEXITCODE -ne 0 -or $runtimeChanges) {
    throw 'Use a clean disposable runtime checkout.'
}

$palmhookCommit = git -C $palmhook rev-parse HEAD
if ($LASTEXITCODE -ne 0) { throw 'Could not identify the Palmhook source commit.' }
$palmhookChanges = git -C $palmhook status --porcelain
if ($LASTEXITCODE -ne 0) { throw 'Could not inspect the Palmhook checkout.' }

git -C $checkoutPath apply --check $patchPath
if ($LASTEXITCODE -ne 0) { throw "Cannot apply the $Runtime adapter." }
git -C $checkoutPath apply $patchPath
if ($LASTEXITCODE -ne 0) { throw "Applying the $Runtime adapter failed." }

if ($Runtime -eq 'scarlettport') {
    $workspace = Join-Path $checkoutPath 'engine'
    # The upstream launcher release uses diagnostics and exports the Agility SDK symbols.
    $binary = 'scarlett'
    $buildCommand = @('rustc', '--features', 'diagnostics')
    $linkerArguments = @('--', '-C', 'link-arg=/EXPORT:D3D12SDKVersion,DATA', '-C', 'link-arg=/EXPORT:D3D12SDKPath,DATA')
} else {
    $workspace = $checkoutPath
    $binary = 'victory'
    $buildCommand = @('build')
    $linkerArguments = @()
}

# Cargo resolves the existing lockfile against this source checkout, including
# palmhook-host as used by palmhook-overlay-d3d12.
$palmhook = $palmhook -replace '\\', '/'
$hostPath = "$palmhook/crates/palmhook-host" | ConvertTo-Json -Compress
$overlayPath = "$palmhook/crates/palmhook-overlay-d3d12" | ConvertTo-Json -Compress
$patchTable = @"

[patch."https://github.com/ifBars/palmhook"]
palmhook-host = { path = $hostPath }
palmhook-overlay-d3d12 = { path = $overlayPath }
"@
Add-Content -LiteralPath (Join-Path $workspace 'Cargo.toml') -Value $patchTable -Encoding utf8

$networkArguments = @()
if ($Offline) { $networkArguments = @('--offline') }
Push-Location -LiteralPath $workspace
try {
    if ($CheckOnly) {
        cargo metadata --format-version 1 --locked --filter-platform $target @networkArguments | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "Locked dependency resolution failed for $Runtime." }
        return
    }

    $out = (New-Item -ItemType Directory -Force $OutputDirectory).FullName
    $targetDir = Join-Path $workspace 'target'
    $toolchain = rustc -Vv
    if ($LASTEXITCODE -ne 0) { throw 'Could not identify the runtime Rust toolchain.' }
    cargo @buildCommand --release --locked --target $target --target-dir $targetDir -p $binary --bin $binary @networkArguments @linkerArguments
    if ($LASTEXITCODE -ne 0) { throw "The $Runtime release build failed." }

    $exe = "$binary.exe"
    $destination = Join-Path $out $exe
    Copy-Item -LiteralPath (Join-Path $targetDir "$target/release/$exe") -Destination $destination
    $sha = (Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash.ToLowerInvariant()
    "$sha  $exe" | Set-Content -LiteralPath (Join-Path $out 'SHA256SUMS') -Encoding ascii
    [ordered]@{
        runtime = $Runtime
        upstream = $preset.upstream
        upstream_commit = $upstreamCommit
        palmhook_commit = $palmhookCommit
        palmhook_dirty = [bool]$palmhookChanges
        adapter_sha256 = (Get-FileHash -LiteralPath $patchPath).Hash.ToLowerInvariant()
        cargo_lock_sha256 = (Get-FileHash -LiteralPath 'Cargo.lock').Hash.ToLowerInvariant()
        rustc = $toolchain -join "`n"
        target = $target
        executable = $exe
        sha256 = $sha
    } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $out 'build.json') -Encoding utf8
} finally {
    Pop-Location
}

# SPDX-License-Identifier: GPL-3.0-only
# Compile the examples as a consumer whose only direct dependency is miuix.
$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
try {
    $workspace = cargo metadata --no-deps --locked --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Could not resolve the workspace' }
    $consumer = Join-Path $workspace.target_directory 'quickstart-consumer'
    [void][IO.Directory]::CreateDirectory($consumer)
    $manifest = Join-Path $consumer 'Cargo.toml'
    $root = $workspace.workspace_root.Replace('\', '/') | ConvertTo-Json -Compress
    $utf8 = [Text.UTF8Encoding]::new($false)
    [IO.File]::WriteAllText($manifest, @"
[workspace]
[package]
name = "miuix-quickstart"
version = "0.0.0"
edition = "2024"
publish = false
[lib]
path = "lib.rs"
[dependencies]
miuix = { path = $root }
[profile.dev]
debug = 0
"@, $utf8)
    # Cargo prunes the copy to this smaller dependency graph.
    Copy-Item -LiteralPath Cargo.lock -Destination (Join-Path $consumer 'Cargo.lock')
    $doc = (Get-Content -LiteralPath src/lib.rs -Encoding utf8) -match '^//!'
    $guides = @('README.md', 'docs/NUMBER_PICKER.md', 'docs/NAVIGATION.md', 'docs/OVERLAYS.md', 'docs/SYMBOLS.md', 'docs/PREFERENCES.md')
    @(
        $doc
        foreach ($path in $guides) {
            $file = Split-Path -Leaf $path
            Copy-Item -LiteralPath $path -Destination (Join-Path $consumer $file)
            '#![doc = include_str!("{0}")]' -f $file
        }
    ) | Set-Content -LiteralPath (Join-Path $consumer 'lib.rs') -Encoding utf8
    cargo test --doc --manifest-path $manifest --target-dir $workspace.target_directory
    if ($LASTEXITCODE -ne 0) { throw 'Library-only quickstarts failed' }
} finally {
    Pop-Location
}

<#
.SYNOPSIS
  Builds target\release\offhandy.exe without the folders of this PC in it.
.DESCRIPTION
  A release build keeps the paths of the source files for error messages: the folder of the user and of the project. This gives them
  neutral names. (Cargo has a setting for it, trim-paths, but not yet in stable Rust.)
#>
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$rustup = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE '.rustup' }
# These replace the flags in .cargo\config.toml, so its setting is here too.
$flags = @('-Ctarget-feature=+crt-static', "--remap-path-prefix=$root=offhandy", "--remap-path-prefix=$cargo=cargo", "--remap-path-prefix=$rustup=rustup")
$before = $env:CARGO_ENCODED_RUSTFLAGS
try {
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f # a path can contain a space
    cargo build --release --locked --manifest-path (Join-Path $root 'Cargo.toml') @args
    if ($LASTEXITCODE) { throw "cargo ended with $LASTEXITCODE" }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $before
}

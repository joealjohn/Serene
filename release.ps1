# Builds the app and then the installer, which contains it. The programs would
# otherwise name folders on this PC, and with them the name of whoever builds them.
$ErrorActionPreference = 'Stop'
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$flags = @(
    '-C', 'target-feature=+crt-static',
    "--remap-path-prefix=$env:USERPROFILE=home",
    "--remap-path-prefix=$cargo=cargo",
    "--remap-path-prefix=$PSScriptRoot=serene"
)
$before = $env:CARGO_ENCODED_RUSTFLAGS, $env:CFLAGS
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
# The same for libraries written in C.
$env:CFLAGS = "$env:CFLAGS /d1trimfile:$cargo\".Trim()
Push-Location $PSScriptRoot
try {
    foreach ($part in 'serene-app', 'serene-setup') {
        cargo build --release -p $part @args
        if ($LASTEXITCODE) { exit $LASTEXITCODE }
    }
    # Never hand out a program that names the person who built it.
    foreach ($name in 'Serene.exe', 'Serene-Setup.exe') {
        $text = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes("$PSScriptRoot\target\release\$name")).Replace("`0", '')
        $user = [regex]::Escape($env:USERNAME)
        $found = [regex]::Matches($text, "(?i)Users[\\/]+$user[\\/][\x20-\x7e]{0,80}")
        if ($found.Count) { Write-Host "$name names a folder of yours $($found.Count) times, such as $($found[0].Value)"; exit 1 }
        Write-Host "$name names no folder of yours."
    }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS, $env:CFLAGS = $before
    Pop-Location
}

# Builds SnapKub, as an installer and as a zip with the installer and the guide in it:
#   pwsh release/pack.ps1
# The results are target/package/SnapKub-Setup-<version>.exe and SnapKub-<version>.zip. Both hold the
# same program, which installs itself when its file name says "setup". Nothing is sent anywhere.
# People pass on the zip where a program file is not let through, and expect it to install.

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Split-Path $PSScriptRoot)

$target = 'x86_64-pc-windows-msvc'
# Not the usual folder, because a SnapKub that is running from there cannot be replaced.
$builds = 'target/next'

$about = cargo metadata --format-version 1 --locked --filter-platform $target | ConvertFrom-Json
$version = ($about.packages | Where-Object name -EQ 'snapkub').version

# The crates whose code ends up in the program, and not those that only help to build it.
$used = cargo tree --package snapkub --edges normal,no-proc-macro --target $target --prefix none --format '{p}' |
    ForEach-Object { ($_ -split ' ')[0, 1] -join ' ' } | Sort-Object -Unique
$crates = $about.packages | Where-Object { $_.source -and "$($_.name) v$($_.version)" -in $used }

# Two crates forgot to bring their licence. They come from the same place as these.
$siblings = @{ 'nom-language' = 'nom'; 'tract-extra' = 'tract-core' }

function Get-Licence($crate) {
    $name = $siblings[$crate.name] ?? $crate.name
    $home_of = Split-Path ($crates | Where-Object name -EQ $name | Select-Object -First 1).manifest_path
    $files = Get-ChildItem $home_of -File | Where-Object Name -Match '^(licen[sc]e|copying|unlicense|notice)'
    # Where people can choose, MIT asks for the least.
    $mit = $files | Where-Object Name -Match 'mit'
    $chosen = @(if ($mit) { $mit } else { $files })
    if (-not $chosen) { throw "No licence found for $($crate.name)" }
    ($chosen | ForEach-Object { (Get-Content $_ -Raw -Encoding utf8).Trim() -replace "`r`n", "`n" }) -join "`n`n"
}

$line = '=' * 80
function Get-Part($title, $text) { "$line`n$title`n$line`n`n$($text.Trim())`n" }
function Get-Text($path) { (Get-Content $path -Raw -Encoding utf8) -replace "`r`n", "`n" }

$rust = Join-Path (rustc --print sysroot) 'share/doc/rust/licenses'
$parts = @(
    Get-Part 'SnapKub' (Get-Text 'LICENSE')
    "SnapKub is made with the work of other people. These are their licences.`n"
    Get-Part 'Prompt (typeface)' (Get-Text 'assets/fonts/OFL.txt')
    Get-Part "OpenThai2.2-OCR-Text by iApp Technology, built on PP-OCRv6-tiny by PaddlePaddle`n(reads text in pictures)" (
        "https://huggingface.co/iapp/OpenThai2.2-OCR-Text-20261127`n`n" +
        (Get-Text 'models/openthai-ocr-text/NOTICE') + "`n" +
        (Get-Text 'models/openthai-ocr-text/LICENSE-APACHE-2.0'))
    Get-Part 'Rust standard library' (
        (Get-Text (Join-Path $rust 'MIT.txt')) -replace '<year> <copyright holders>', 'The Rust Project Developers')
)
$parts += $crates | Group-Object { Get-Licence $_ } | Sort-Object { $_.Group[0].name } | ForEach-Object {
    $names = $_.Group | Sort-Object name | ForEach-Object { "$($_.name) $($_.version)" }
    Get-Part ($names -join "`n") $_.Name
}

$package = 'target/package'
# Put together elsewhere, because people may have a SnapKub open that they started from the results.
$folder = Join-Path $builds 'SnapKub'
if (Test-Path $folder) { Remove-Item $folder -Recurse -Force }
New-Item $folder, $package -ItemType Directory -Force | Out-Null
$licences = Join-Path $folder 'LICENSES.txt'
$parts -join "`n" | Set-Content $licences -Encoding utf8

# The compiler writes where every source file was, and that names whoever packs. Of several that fit, the
# last one counts. These flags come on top of those in .cargo/config.toml.
$places = [ordered]@{
    $HOME = 'home'
    ($env:CARGO_HOME ?? (Join-Path $HOME '.cargo')) = 'cargo'
    (Get-Location).Path = 'SnapKub'
}
$flags = $places.Keys | ForEach-Object { "'--remap-path-prefix=$_=$($places[$_])'" }

# The installer puts the licences next to the program, so they go into it.
$env:SNAPKUB_LICENCES = (Resolve-Path $licences).Path
try {
    cargo build --quiet --release --locked --package snapkub --target-dir $builds `
        --config "target.$target.rustflags=[$($flags -join ', ')]"
}
finally { Remove-Item Env:SNAPKUB_LICENCES }

$program = [IO.File]::ReadAllText((Resolve-Path "$builds/release/snapkub.exe"), [Text.Encoding]::Latin1)
foreach ($place in $places.Keys) {
    $spelled = ($place -split '[\\/]+' | ForEach-Object { [regex]::Escape($_) }) -join '[\\/]+'
    if ([regex]::IsMatch($program, $spelled, 'IgnoreCase')) { throw "The program still names $place" }
}

Copy-Item "$builds/release/snapkub.exe" (Join-Path $folder 'SnapKub-Setup.exe')
Copy-Item 'release/วิธีใช้.txt' $folder
$setup = Join-Path $package "SnapKub-Setup-$version.exe"
Copy-Item "$builds/release/snapkub.exe" $setup

$zip = Join-Path $package "SnapKub-$version.zip"
Compress-Archive $folder $zip -Force
Get-Item $setup, $zip, (Join-Path $folder '*') | Select-Object Name, Length

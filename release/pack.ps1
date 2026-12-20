# Builds SnapKub and puts it into a zip with everything that has to go with it:
#   pwsh release/pack.ps1
# The result is target/package/SnapKub-<version>.zip. Nothing is sent anywhere.

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Split-Path $PSScriptRoot)

$target = 'x86_64-pc-windows-msvc'
# Not the usual folder, because a SnapKub that is running from there cannot be replaced.
$builds = 'target/next'
cargo build --quiet --release --locked --package snapkub --target-dir $builds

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
    "SnapKub is made with the work of other people. These are their licences.`n"
    Get-Part 'Prompt (typeface)' (Get-Text 'assets/fonts/OFL.txt')
    Get-Part 'OpenThai OCR-Text (reads text in pictures)' (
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
$folder = Join-Path $package 'SnapKub'
if (Test-Path $package) { Remove-Item $package -Recurse -Force }
New-Item $folder -ItemType Directory | Out-Null
Copy-Item "$builds/release/snapkub.exe" (Join-Path $folder 'SnapKub.exe')
Copy-Item 'release/วิธีใช้.txt' $folder
$parts -join "`n" | Set-Content (Join-Path $folder 'LICENSES.txt') -Encoding utf8

$zip = Join-Path $package "SnapKub-$version.zip"
Compress-Archive $folder $zip
Get-Item $zip, (Join-Path $folder '*') | Select-Object Name, Length

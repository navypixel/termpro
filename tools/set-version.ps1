# Sets the version of the next release everywhere it is stored.
#   tools\set-version.ps1 1.0.1 "Fixed this" "Added that"
# The notes are what people see in the "Update available" popup.
# Upload docs\latest.json to the releases page LAST, once the new files can be
# downloaded: that is the moment installed copies start offering the update.
param(
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [Parameter(Mandatory, ValueFromRemainingArguments)][string[]]$Notes
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$utf8 = New-Object System.Text.UTF8Encoding $false

function Edit-Text($file, $pattern, $replacement) {
    $path = Join-Path $root $file
    $text = [IO.File]::ReadAllText($path)
    $re = [regex]$pattern
    if (-not $re.IsMatch($text)) { throw "No version found in $file" }
    [IO.File]::WriteAllText($path, $re.Replace($text, $replacement, 1), $utf8)
    "  $file"
}

"Version $Version set in:"
Edit-Text 'Cargo.toml' '(?m)^version = "[^"]+"' "version = `"$Version`""
Edit-Text 'Cargo.lock' '(?m)(^name = "termpro"\r?\nversion = )"[^"]+"' "`${1}`"$Version`""
Edit-Text 'tauri.conf.json' '"version": "[^"]+"' "`"version`": `"$Version`""
$json = [ordered]@{ version = $Version; notes = @($Notes) } | ConvertTo-Json
[IO.File]::WriteAllText((Join-Path $root 'docs\latest.json'), $json + "`n", $utf8)
'  docs\latest.json'
''
'Next: add the version to CHANGELOG.md, run build.bat, upload the three exes'
'from dist to the releases page, then upload docs\latest.json last.'

# Makes the play guide for the release zip, in English (GUIDE.html) and Spanish (GUIA.html): the
# pages of docs/ as web pages, with their pictures in guide\, so that they open with a double
# click. Needs PowerShell 7.
#   pwsh scripts/guide_html.ps1 <folder>
param([Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = "Stop"
$docs = Join-Path $PSScriptRoot "../docs"
New-Item -ItemType Directory -Force (Join-Path $Out "guide") | Out-Null
foreach ($page in @(@("GUIDE", "en", "play guide"), @("GUIA", "es", "guía para jugar"))) {
$name, $lang, $title = $page
$body = (ConvertFrom-Markdown -Path (Join-Path $docs "$name.md")).Html
$body = $body -replace 'href="(GUIDE|GUIA)\.md"', 'href="$1.html"'
$html = @"
<!DOCTYPE html>
<html lang="$lang">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>GTA VI VR: $title</title>
<style>
body { max-width: 900px; margin: 0 auto; padding: 24px 20px 60px; background: #0b0f13; color: #e6ebef;
  font: 17px/1.6 "Segoe UI", Inter, Helvetica, Arial, sans-serif; }
h2 { margin-top: 2.2em; padding-top: .8em; border-top: 1px solid #33404d; }
h3 { margin-top: 2em; }
a { color: #6cb8ff; }
img { max-width: 100%; height: auto; border-radius: 12px; }
table { border-collapse: collapse; width: 100%; }
th, td { padding: 8px 12px; border: 1px solid #33404d; text-align: left; vertical-align: top; }
code { padding: 1px 5px; border-radius: 4px; background: #19212a; overflow-wrap: anywhere; }
</style>
</head>
<body>
$body
</body>
</html>
"@
Set-Content -Path (Join-Path $Out "$name.html") -Value $html -Encoding utf8
}
Copy-Item (Join-Path $docs "guide/*") (Join-Path $Out "guide") -Recurse -Force
Copy-Item (Join-Path $docs "launcher.png") $Out

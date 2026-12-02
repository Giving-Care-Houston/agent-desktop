param([Parameter(Mandatory)][string]$Binary)
$text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($Binary))
$found = [regex]::Matches($text, '(?i)(vcruntime|msvcp)\d*\.dll|api-ms-win-crt-[a-z-]+\.dll') | ForEach-Object { $_.Value } | Sort-Object -Unique
if ($found) { Write-Host "FAIL: $Binary imports $($found -join ', ')"; exit 1 }
Write-Host "OK: $Binary has no redistributable runtime import"

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '../../..')).Path
function Assert-PaperEvidence([bool]$condition, [string]$message) {
    if (-not $condition) { throw $message }
}
& (Join-Path $root 'outputs/research_agent/W13-20261221/audit_claims.ps1')
$d05 = @(Import-Csv (Join-Path $root 'outputs/research_agent/W01-20261221/D05_AUDIT.csv'))
Assert-PaperEvidence ($d05.Count -eq 18) 'D05 count'
Assert-PaperEvidence (@($d05 | Where-Object { $_.pass -ne 'True' -or $_.members -notin @('4','8','16') }).Count -eq 0) 'D05 scope'
$w09dir = Join-Path $root 'outputs/research_agent/W09-20261221'
$w09 = @(Import-Csv (Join-Path $w09dir 'W09_RESULTS.csv'))
Assert-PaperEvidence ($w09.Count -eq 8) 'W09 count'
foreach ($row in $w09) {
    Assert-PaperEvidence ($row.state -in @('OLD','NEW')) ('W09 state ' + $row.case)
    foreach ($suffix in @('crash.log','verify.log')) {
        Assert-PaperEvidence (Test-Path (Join-Path $w09dir ($row.case + '.' + $suffix))) ('W09 log missing ' + $row.case)
    }
}
$w10 = @(Import-Csv (Join-Path $root 'outputs/research_agent/W10-20261221/W10_AUDIT.csv'))
foreach ($row in $w10) {
    $hash = (Get-FileHash -LiteralPath (Join-Path $root $row.path) -Algorithm SHA256).Hash
    Assert-PaperEvidence ($hash -eq $row.sha256) ('W10 hash mismatch: ' + $row.path)
}
Write-Output ('PASS: D05 ' + $d05.Count + ', W09 ' + $w09.Count + ', W10 indexed logs ' + $w10.Count)

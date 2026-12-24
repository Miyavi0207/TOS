$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '../../..')).Path
function Assert-ClaimEvidence([bool]$condition, [string]$message) {
    if (-not $condition) { throw $message }
}
function Get-FiveRunMedian($values) {
    $sorted = @($values | ForEach-Object { [double]$_ } | Sort-Object)
    Assert-ClaimEvidence ($sorted.Count -eq 5) 'Expected five samples'
    return $sorted[2]
}
$d15 = @(Import-Csv (Join-Path $root 'outputs/research_agent/W06-20261221/D15_RUNS.csv'))
foreach ($row in $d15) {
    $hash = (Get-FileHash -LiteralPath (Join-Path $root $row.log) -Algorithm SHA256).Hash
    Assert-ClaimEvidence ($hash -eq $row.sha256) ('D15 hash mismatch: ' + $row.log)
}
$g = @($d15 | Where-Object mode -eq 'CE_GROUP')
$p = @($d15 | Where-Object mode -eq 'CE_PER_INODE')
Assert-ClaimEvidence ((Get-FiveRunMedian $g.commit_us) -eq 1468400) 'D15 group median'
Assert-ClaimEvidence ((Get-FiveRunMedian $p.commit_us) -eq 1175529) 'D15 per-inode median'
Assert-ClaimEvidence (@($g | Where-Object { $_.wreq -ne '85' -or $_.flush -ne '2' }).Count -eq 0) 'D15 group counters'
Assert-ClaimEvidence (@($p | Where-Object { $_.wreq -ne '108' -or $_.flush -ne '18' }).Count -eq 0) 'D15 per-inode counters'
$w07dir = Join-Path $root 'outputs/research_agent/W07-20261221'
$w07 = @(Import-Csv (Join-Path $w07dir 'W07_RUNS.csv'))
foreach ($row in $w07) {
    $path = Join-Path $w07dir ($row.case + '-r' + $row.run + '.log')
    $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
    Assert-ClaimEvidence ($hash -eq $row.sha256) ('W07 hash mismatch: ' + $path)
}
$ag = @($w07 | Where-Object 'case' -eq 'app-group')
$ap = @($w07 | Where-Object 'case' -eq 'app-per-inode')
Assert-ClaimEvidence ((Get-FiveRunMedian $ag.commit_us) -eq 413410) 'W07 group median'
Assert-ClaimEvidence ((Get-FiveRunMedian $ap.commit_us) -eq 281622) 'W07 per-inode median'
Write-Output ('PASS: D15 ' + $d15.Count + ' logs, W07 ' + $w07.Count + ' logs; medians and D15 counters verified.')

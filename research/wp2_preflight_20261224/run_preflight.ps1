param(
  [string]$SourceRoot = "..\..\source\Alien-main"
)
$ErrorActionPreference = 'Stop'
$files = Get-ChildItem (Join-Path $SourceRoot '_dbfs2_alien\dbfs2\src') -Recurse -Filter *.rs
$tx = @()
foreach ($file in $files) {
  $lines = Get-Content $file.FullName
  $fn = ''
  for ($i = 0; $i -lt $lines.Count; $i++) {
    if ($lines[$i] -match '^(pub )?fn\s+([A-Za-z0-9_]+)') { $fn = $Matches[2] }
    if ($lines[$i] -match 'tx\(true\)') {
      $tx += [pscustomobject]@{
        path = $file.FullName
        line = $i + 1
        function = $fn
        text = $lines[$i].Trim()
      }
    }
  }
}
$tx | Sort-Object path,line | Format-Table -AutoSize
$patterns = 'syscall_func\((2010|2011|2012|2013)\)','WRITE_GATE','ReserveSlot','deny_if_frozen','reservation'
foreach ($pattern in $patterns) {
  $hits = rg -n --glob '*.rs' $pattern $SourceRoot 2>$null
  if ($LASTEXITCODE -eq 0) { "[$pattern]"; $hits } else { "[$pattern] NONE" }
}

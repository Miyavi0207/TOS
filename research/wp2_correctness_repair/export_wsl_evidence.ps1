param([Parameter(Mandatory=$true)][string]$Source,[Parameter(Mandatory=$true)][string]$Destination)
$ErrorActionPreference='Stop'
New-Item -ItemType Directory -Force $Destination | Out-Null
$w=[Diagnostics.ProcessStartInfo]::new(); $w.FileName='wsl.exe'; $w.UseShellExecute=$false; $w.RedirectStandardOutput=$true
foreach($a in @('--cd','/tmp','--exec','tar','--format=ustar','--exclude=*.img','--exclude=*.gz','-cf','-','-C',$Source,'.')){$w.ArgumentList.Add($a)}
$t=[Diagnostics.ProcessStartInfo]::new(); $t.FileName='tar.exe'; $t.UseShellExecute=$false; $t.RedirectStandardInput=$true
foreach($a in @('-xf','-','-C',$Destination)){$t.ArgumentList.Add($a)}
$wp=[Diagnostics.Process]::Start($w); $tp=[Diagnostics.Process]::Start($t)
try {$wp.StandardOutput.BaseStream.CopyTo($tp.StandardInput.BaseStream)} finally {$tp.StandardInput.Close()}
$wp.WaitForExit(); $tp.WaitForExit()
if($wp.ExitCode -ne 0 -or $tp.ExitCode -ne 0){throw "Export failed $($wp.ExitCode) $($tp.ExitCode)"}
$lines=Get-ChildItem $Destination -Recurse -File | Where-Object {$_.Name -ne 'SHA256SUMS'} | Sort-Object FullName | ForEach-Object {
    "$((Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower())  $([IO.Path]::GetRelativePath($Destination,$_.FullName).Replace('\','/'))"
}
[IO.File]::WriteAllText((Join-Path $Destination 'SHA256SUMS'),($lines -join "`n")+"`n",[Text.UTF8Encoding]::new($false))
Write-Output "Exported $($lines.Count) files"

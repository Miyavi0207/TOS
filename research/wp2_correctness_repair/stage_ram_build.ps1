$ErrorActionPreference='Stop'
$root='/dev/shm/wp2build'
function Invoke-TransferArchive([string]$base,[string[]]$items,[string]$destination,[string[]]$excludes) {
    & wsl.exe --cd /tmp --exec mkdir -p $destination
    $tar=[Diagnostics.ProcessStartInfo]::new()
    $tar.FileName='tar.exe'; $tar.UseShellExecute=$false; $tar.RedirectStandardOutput=$true
    foreach($v in @('-cf','-','-C',$base)+$excludes+$items){$tar.ArgumentList.Add($v)}
    $w=[Diagnostics.ProcessStartInfo]::new()
    $w.FileName='wsl.exe'; $w.UseShellExecute=$false; $w.RedirectStandardInput=$true
    foreach($v in @('--cd','/tmp','--exec','tar','-xf','-','-C',$destination)){$w.ArgumentList.Add($v)}
    $wp=[Diagnostics.Process]::Start($w); $tp=[Diagnostics.Process]::Start($tar)
    try {$tp.StandardOutput.BaseStream.CopyTo($wp.StandardInput.BaseStream)} finally {$wp.StandardInput.Close()}
    $tp.WaitForExit(); $wp.WaitForExit()
    if($tp.ExitCode -ne 0 -or $wp.ExitCode -ne 0){throw "archive transfer failed $($tp.ExitCode) $($wp.ExitCode)"}
}
$tc='nightly-2024-05-01-x86_64-unknown-linux-gnu'
$base="D:\Codex\rustup-home\toolchains\$tc"
$files=@('bin','lib/rustlib/x86_64-unknown-linux-gnu/lib','lib/rustlib/riscv64gc-unknown-none-elf/lib')+@(Get-ChildItem "$base\lib" -File | ForEach-Object {"lib/$($_.Name)"})
Invoke-TransferArchive $base $files "$root/toolchain" @()
Write-Output 'TOOLCHAIN READY'
Invoke-TransferArchive 'D:\Codex' @('cargo-home') $root @()
Write-Output 'CACHE READY'
Invoke-TransferArchive 'D:\Codex\2026-12-16\acm-transactions-on-storage-tos\github-tos\source' @('Alien-main') "$root/source" @('--exclude=Alien-main/target','--exclude=Alien-main/work','--exclude=Alien-main/.git')
Write-Output 'SOURCE READY'

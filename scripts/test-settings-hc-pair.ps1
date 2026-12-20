param([Parameter(Mandatory)][string]$Candidate,[Parameter(Mandatory)][string]$Output)
$ErrorActionPreference='Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted') {throw 'Disposable hosted Windows runner only'}
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class ContrastFixture {
    [StructLayout(LayoutKind.Sequential)] struct HC { public uint Size, Flags; public IntPtr Scheme; }
    public sealed class State { public uint Flags; public string Scheme; }
    [DllImport("user32.dll", EntryPoint="SystemParametersInfoW", SetLastError=true)]
    static extern bool SPI(uint action, uint size, ref HC hc, uint notify);
    public static State Get() {
        var c=new HC {Size=(uint)Marshal.SizeOf(typeof(HC))};
        if(!SPI(0x42,c.Size,ref c,0)) throw new System.ComponentModel.Win32Exception();
        // Read a copy without assuming ownership of the Windows buffer.
        // This isolated verifier exits immediately after the pair.
        return new State {Flags=c.Flags, Scheme=c.Scheme==IntPtr.Zero?null:Marshal.PtrToStringUni(c.Scheme)};
    }
    public static void Set(uint flags,string scheme) {
        var owned=scheme==null?IntPtr.Zero:Marshal.StringToHGlobalUni(scheme);
        var c=new HC {Size=(uint)Marshal.SizeOf(typeof(HC)),Flags=flags,Scheme=owned};
        try {if (!SPI(0x43,c.Size,ref c,2)) throw new System.ComponentModel.Win32Exception();}
        finally {if (owned!=IntPtr.Zero) Marshal.FreeHGlobal(owned);}
    }
}
'@
$outDir=New-Item $Output -ItemType Directory -Force
$baseline=Join-Path $env:RUNNER_TEMP 'focus-public-0.1.25.exe'
Invoke-WebRequest 'https://github.com/native-rs/srez/releases/download/v0.1.25/Srez-Preview-Setup-0.1.25-x64.exe' -OutFile $baseline
if ((Get-FileHash $baseline).Hash -ne '22c6bd08f4126dc5ebfb48a1509062ca7e8a325c345c0640dd0ac59f24b4f672') {throw 'Wrong public installer'}
$dir=Join-Path $env:LOCALAPPDATA 'Programs\native\Srez Preview'
$exe=Join-Path $dir 'Srez.exe'; $uninstaller=Join-Path $dir 'Uninstall.exe'
if (Test-Path -LiteralPath $dir) {throw 'Expected fresh test account'}
function Invoke-FixtureSetup([string]$file) {
    $p=Start-Process $file -ArgumentList '/silent' -PassThru
    try { $null=$p.Handle; if (!$p.WaitForExit(90000) -or $p.ExitCode -ne 0) {throw "Setup failed ($file, $($p.ExitCode))"} }
    finally {$p.Dispose()}
}
Write-Host "Reading original high-contrast flags"
$before=[ContrastFixture]::Get()
Write-Host "Preserving initial flags: $($before.Flags)"
try {
    if (($before.Flags -band 1) -eq 0) {[ContrastFixture]::Set(($before.Flags -bor 1),$before.Scheme)}
    Write-Host 'Temporary high-contrast mode selected'
    Start-Sleep -Seconds 2
    if (([ContrastFixture]::Get().Flags -band 1) -ne 1) {throw 'OS did not enter high contrast'}
    $signatures=@{};$proof=[ordered]@{}
    foreach ($kind in 'baseline','candidate') {
        $package=if($kind -eq 'baseline'){$baseline}else{$Candidate}
        Invoke-FixtureSetup $package
        $sub=Join-Path $outDir.FullName $kind
        powershell.exe -STA -NoProfile -File scripts/test-settings-keyboard.ps1 -Binary $exe -Output $sub -CompareFocus
        if ($LASTEXITCODE) {throw "$kind keyboard/pointer test failed"}
        $g=Get-Content (Join-Path $sub 'geometry.json') -Raw | ConvertFrom-Json
        $a=[Drawing.Bitmap]::new((Join-Path $sub 'srez-settings-video-focus-30-raw.png'))
        $b=[Drawing.Bitmap]::new((Join-Path $sub 'srez-settings-video-pointer-30-raw.png'))
        $change=@(); $xor=$true
        try {
            # Same selected '30 FPS' control and pointer parked outside. Sample only
            # its horizontal top/side inset, not a cursor or focus on a different row.
            $hline=[int]($g.clientY+172*$g.height/440);$x0=[int]($g.clientX+422*$g.width/608)
            for ($y=0; $y -lt [Math]::Ceiling(8*$g.height/440);$y++) {
                for ($i=[int](12*$g.width/608); $i -lt [int](64*$g.width/608); $i++) {
                    $v1=$a.GetPixel($x0+$i,$hline+$y).ToArgb()
                    $v0=$b.GetPixel($x0+$i,$hline+$y).ToArgb()
                    if($v1 -ne $v0) {$change+="$i,$y";if((($v1 -bxor $v0) -band 0xffffff) -ne 0xffffff){$xor=$false}}
                }
            }
        } finally {$a.Dispose();$b.Dispose()}
        if($change.Count -lt 8) {throw "$kind lacks visible keyboard-only focus in high contrast"}
        if(!$xor) {throw "$kind focus does not use a system XOR cue"}
        $signatures[$kind]=$change -join ';'
        $proof[$kind]=[ordered]@{geom=$g;systemCuePixels=$change.Count;xor=$xor;setupSha=(Get-FileHash $package).Hash}
        $proof|ConvertTo-Json -Depth 6|Set-Content (Join-Path $outDir.FullName 'high-contrast.json')
        Invoke-FixtureSetup $uninstaller
        $sw=[Diagnostics.Stopwatch]::StartNew()
        while((Test-Path -LiteralPath $uninstaller) -and $sw.ElapsedMilliseconds -lt 15000){Start-Sleep -Milliseconds 100}
        if((Test-Path -LiteralPath $exe) -or (Test-Path -LiteralPath $uninstaller)){throw 'Failed to remove owned install'}
    }
    if ($signatures.baseline -cne $signatures.candidate -or $proof.baseline.geom.dpi -ne $proof.candidate.geom.dpi -or $proof.baseline.geom.installedSha -eq $proof.candidate.geom.installedSha){throw 'Mismatch in real system focus cue/binaries/DPI'}
    Write-Host "PASS public and candidate: identical $($proof.candidate.systemCuePixels) system XOR pixels at $($proof.candidate.geom.dpi) DPI, absent after mouse action"
} finally {
    if (($before.Flags -band 1) -eq 0) {[ContrastFixture]::Set($before.Flags,$before.Scheme)}
    if ((([ContrastFixture]::Get()).Flags -band 1) -ne ($before.Flags -band 1)){throw 'Failed to restore contrast mode'}
}
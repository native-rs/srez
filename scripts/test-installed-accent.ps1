# Requires disposable hosted Windows; never change theme, bindings or files on a user's machine.
param([Parameter(Mandatory)][string]$Binary,[Parameter(Mandatory)][string]$Output)
$ErrorActionPreference='Stop'
if(!$IsWindows -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or ![Environment]::UserInteractive){throw 'Disposable, interactive GitHub Windows runner required'}
$exe=(Resolve-Path $Binary).Path
$app=[IO.Path]::GetFileNameWithoutExtension($exe).ToLowerInvariant()
if ($app -notin 'srez','run' -or $env:GITHUB_REPOSITORY -cne "native-rs/$app"){throw 'Unrecognized installed application/product'}
if(Get-Process -Name $app -ErrorAction SilentlyContinue){throw 'Another instance is already running'}
Add-Type -AssemblyName System.Windows.Forms,System.Drawing
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
public static class NativeColourProbe {
 [StructLayout(LayoutKind.Sequential)] public struct Point {public int X,Y;}
 [StructLayout(LayoutKind.Sequential)] public struct Rect {public int L,T,R,B;}
 [StructLayout(LayoutKind.Sequential)] public struct HC {public uint cb, flags;public IntPtr scheme;}
 [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
 [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h,out Rect r);
 [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h,ref Point p);
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
 [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point p);
 [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h,uint flags);
 [DllImport("dwmapi.dll")] public static extern int DwmFlush();
 public static bool OwnsPoint(IntPtr root,int x,int y) {
   var hit=WindowFromPoint(new Point { X=x, Y=y });
   return hit!=IntPtr.Zero && (hit==root || GetAncestor(hit,2)==root);
 }
 [DllImport("user32.dll")] public static extern uint GetSysColor(int i);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern bool SystemParametersInfoW(uint a,uint p,ref HC hc,uint f);
 public static HC Read() {var h=new HC();h.cb=(uint)Marshal.SizeOf(h);if(!SystemParametersInfoW(66,h.cb,ref h,0))throw new Exception("SPI_GET failed");return h; }
 public static void SetMode(uint flags) {var h=Read();h.flags=flags; if(!SystemParametersInfoW(67,h.cb,ref h,2))throw new Exception("SPI_SET failed"); }
 public static int RGB(uint w) {return (int)(((w&255)<<16)|(w&0xff00)|((w>>16)&255));}
}
'@
[void][NativeColourProbe]::SetProcessDPIAware()
$e=(New-Item $Output -ItemType Directory -Force).FullName
$base=Join-Path $env:RUNNER_TEMP ("accent-{0}-{1}" -f $app,[guid]::NewGuid().ToString('N'))
$look=Join-Path $base 'native/core/look.v1.txt'
$null=New-Item (Split-Path $look) -ItemType Directory -Force
$receipt=[Collections.Generic.List[object]]::new()
function Show-Real([string]$colour,[bool]$hc,[string]$label){
    $other=if($app -eq 'srez'){'run'}else{'srez'}
    [IO.File]::WriteAllText($look,("accent.{0}=orange{2}accent.{1}={3}{2}" -f $other,$app,[Environment]::NewLine,$colour),[Text.UTF8Encoding]::new($false))
    $info=[Diagnostics.ProcessStartInfo]::new($exe);$info.UseShellExecute=$false
    $info.EnvironmentVariables['LOCALAPPDATA']=$base;$info.EnvironmentVariables['APPDATA']=$base
    if($app -eq 'srez'){ $info.Arguments='--settings' }
    $p=[Diagnostics.Process]::Start($info)
    try{
        $h=[IntPtr]::Zero
        for($i=0;$i -lt 100;$i++){
            $p.Refresh();if($p.HasExited){throw "Installed $app exited with $($p.ExitCode)"}
            $h=$p.MainWindowHandle
            if($h -ne [IntPtr]::Zero){[void][NativeColourProbe]::SetForegroundWindow($h)
                if([NativeColourProbe]::GetForegroundWindow() -eq $h){break}}
            Start-Sleep -Milliseconds 100
        }
        if($p.Path -ine $exe -or $h -eq [IntPtr]::Zero -or [NativeColourProbe]::GetForegroundWindow() -ne $h){throw 'No real foreground window for installed PE'}
        if($app -eq 'run'){
            [Windows.Forms.SendKeys]::SendWait('^f')
            [Windows.Forms.SendKeys]::SendWait('NativeAccentSelectionFixtureMMMMMMMMMMMM')
            [Windows.Forms.SendKeys]::SendWait('^a')
        }
        Start-Sleep -Milliseconds 850
        $r=New-Object NativeColourProbe+Rect;$pt=New-Object NativeColourProbe+Point
        if(![NativeColourProbe]::GetClientRect($h,[ref]$r) -or ![NativeColourProbe]::ClientToScreen($h,[ref]$pt)){throw 'Missing client surface'}
        # Restrict to actual field/selected chip, not unrelated icons or OS chrome.
        if($app -eq 'run') { $x=6;$y=2;$w=$r.R-12;$ht=[Math]::Min(82,$r.B-2) }
        else { $x=[int]($r.R*246/608);$y=[int]($r.B*226/440);$w=[int]($r.R*335/608);$ht=[int]($r.B*32/440) }
        $im=[Drawing.Bitmap]::new($w,$ht);$g=[Drawing.Graphics]::FromImage($im)
        try{
            # An HC theme switch is asynchronous. "Please wait" can cover the client even
            # after SPI_GETHIGHCONTRAST changes and SetForegroundWindow succeeds.
            $until=[DateTime]::UtcNow.AddSeconds(35);$frames=0;$attempts=0;$occluded=0
            $left=$pt.X+$x;$top=$pt.Y+$y
            do {
                $attempts++
                if([NativeColourProbe]::GetForegroundWindow() -ne $h){[void][NativeColourProbe]::SetForegroundWindow($h)}
                [void][NativeColourProbe]::DwmFlush()
                $owned=([NativeColourProbe]::GetForegroundWindow() -eq $h)
                foreach($cx in @(2,([int]($w/2)),($w-3))){
                    foreach($cy in @(2,([int]($ht/2)),($ht-3))){
                        if(![NativeColourProbe]::OwnsPoint($h,($left+$cx),($top+$cy))){$owned=$false}
                    }
                }
                $g.CopyFromScreen($left,$top,0,0,$im.Size)
                $expected=if($hc){@([NativeColourProbe]::RGB([NativeColourProbe]::GetSysColor(13)))}
                    elseif($colour -eq 'rose'){@(0xd3c4c7,0x54474a)}else{@(0xbfcccc,0x414f4e)}
                $otherPaint=if($colour -eq 'rose'){@(0xbfcccc,0x414f4e)}else{@(0xd3c4c7,0x54474a)}
                $hits=0;$wrong=0
                for($cy=0;$cy -lt $ht;$cy++){for($cx=0;$cx -lt $w;$cx++){
                    $n=$im.GetPixel($cx,$cy).ToArgb() -band 0xffffff
                    if($n -in $expected){$hits++};if($n -in $otherPaint -and $n -notin $expected){$wrong++}
                }}
                if(!$owned){$occluded++}
                if($owned -and $hits -ge 48 -and $wrong -le 3){$frames++}else{$frames=0}
                if($frames -ge 2){break}
                if($attempts -eq 1){$im.Save((Join-Path $e "$label-first.png"),[Drawing.Imaging.ImageFormat]::Png)}
                Start-Sleep -Milliseconds 180
            } while([DateTime]::UtcNow -lt $until -and !$p.HasExited)
            $im.Save((Join-Path $e "$label.png"),[Drawing.Imaging.ImageFormat]::Png)
            if($frames -lt 2){throw "$app $label lacks two visible selected-colour frames: matching=$hits wrong=$wrong owned=$owned attempts=$attempts occluded=$occluded"}
            $receipt.Add([ordered]@{sample=$label;stored=$colour;system_contrast=$hc;selected_pixels=$hits;other_pixels=$wrong;client_width=$r.R;client_height=$r.B;owned_frames=$frames;attempts=$attempts;occluded=$occluded})
        } finally {$g.Dispose();$im.Dispose()}
    }finally{
        if(!$p.HasExited){ if($app -eq 'run'){[void]$p.CloseMainWindow()}; if(!$p.WaitForExit(700)){$p.Kill();[void]$p.WaitForExit(4500)} };$p.Dispose()
    }
}
$old=[NativeColourProbe]::Read()
if(($old.flags -band 1) -ne 0){throw 'Requires a fresh standard contrast test runner'}
try{
    Show-Real rose $false 'rose';Show-Real teal $false 'teal'
    if($receipt[0].client_width -ne $receipt[1].client_width -or $receipt[0].client_height -ne $receipt[1].client_height){throw 'Changing the accent moved the layout'}
    [NativeColourProbe]::SetMode($old.flags -bor 1)
    if((([NativeColourProbe]::Read()).flags -band 1) -eq 0){throw 'High contrast did not activate'}
    Show-Real rose $true 'system-contrast'
}finally{
    try{if((([NativeColourProbe]::Read()).flags -band 1) -ne ($old.flags -band 1)){[NativeColourProbe]::SetMode($old.flags)}
        if((([NativeColourProbe]::Read()).flags -band 1) -ne ($old.flags -band 1)){throw 'Did not restore original contrast'}
    } finally {ConvertTo-Json -InputObject @($receipt.ToArray()) -Depth 4 | Set-Content (Join-Path $e 'observations.json')}
}
Write-Host "PASS: installed $app uses both saved accents without reflow; real Windows high-contrast highlight wins"

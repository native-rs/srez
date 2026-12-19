# Shared end-to-end UI test fixture. It never writes the integration marker or sends Bridge messages.
# Call from a disposable hosted Windows test only, with the exact installed Hub path.
Add-Type -AssemblyName System.Drawing,System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class NativeHubLinkQa {
    [StructLayout(LayoutKind.Sequential)] public struct Point {public int X,Y;}
    [StructLayout(LayoutKind.Sequential)] public struct Rect {public int L,T,R,B;}
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hwnd,int cmd);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd,out Rect r);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hwnd,ref Point p);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags,uint x,uint y,uint data,UIntPtr extra);
}
'@
[void][NativeHubLinkQa]::SetProcessDPIAware()
function Wait-ForHubUi([scriptblock]$Condition,[string]$Failure,[int]$Millis=10000) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        [Windows.Forms.Application]::DoEvents()
        if (& $Condition) { return }
        Start-Sleep -Milliseconds 45
    } while ($clock.ElapsedMilliseconds -lt $Millis)
    throw $Failure
}
function Focus-HubLink($Hub) {
    [void]$Hub.Shell.AppActivate($Hub.Proc.Id)
    [void][NativeHubLinkQa]::SetForegroundWindow($Hub.Hwnd)
    Wait-ForHubUi { [NativeHubLinkQa]::GetForegroundWindow() -eq $Hub.Hwnd } 'Hub window did not receive foreground'
}
function Get-HubOrigin($Hub) {
    $r=[NativeHubLinkQa+Rect]::new()
    $p=[NativeHubLinkQa+Point]::new()
    if (![NativeHubLinkQa]::GetClientRect($Hub.Hwnd,[ref]$r) -or
        ![NativeHubLinkQa]::ClientToScreen($Hub.Hwnd,[ref]$p) -or
        $r.R -ne 1024 -or $r.B -ne 720 -or [NativeHubLinkQa]::GetDpiForWindow($Hub.Hwnd) -ne 96) {
        throw 'Expected actual Hub maximized to known 1024x720 @96 DPI runner fixture'
    }
    return $p
}
function Save-HubLinkFrame($Hub,[string]$Label) {
    $p=Get-HubOrigin $Hub
    $bitmap=[Drawing.Bitmap]::new(1024,720)
    $v=[Drawing.Graphics]::FromImage($bitmap)
    try {
        $v.CopyFromScreen($p.X,$p.Y,0,0,$bitmap.Size)
        $bitmap.Save((Join-Path $Hub.Out "$Label.png"),[Drawing.Imaging.ImageFormat]::Png)
    } finally { $v.Dispose(); $bitmap.Dispose() }
}
function Open-InstalledHubLink([string]$ExpectedExe,[string]$Out) {
    $wscript=New-Object -ComObject WScript.Shell
    $programs=[Environment]::GetFolderPath('Programs')
    $links=@(Get-ChildItem -LiteralPath $programs -Filter 'Hub.lnk' -File -Recurse)
    if ($links.Count -ne 1 -or $wscript.CreateShortcut($links[0].FullName).TargetPath -ine $ExpectedExe) {
        throw 'Hub shortcut mismatch'
    }
    Start-Process -FilePath $links[0].FullName
    Wait-ForHubUi { 
        @(Get-Process Hub -ErrorAction SilentlyContinue | Where-Object { $_.Path -ieq $ExpectedExe -and $_.MainWindowHandle -and $_.MainWindowTitle -eq 'native. / Hub' }).Count -eq 1
    } 'Standard shortcut did not open Hub UI' 35000
    $app=Get-Process Hub -ErrorAction Stop | Where-Object { $_.Path -ieq $ExpectedExe -and $_.MainWindowHandle -and $_.MainWindowTitle -eq 'native. / Hub' }
    [void][NativeHubLinkQa]::ShowWindow($app.MainWindowHandle,3)
    $handle=[PSCustomObject]@{Proc=$app;Hwnd=$app.MainWindowHandle;Shell=$wscript;Out=$Out}
    Focus-HubLink $handle
    $null=Get-HubOrigin $handle
    return $handle
}
function Invoke-HubLinkMenu($Hub,[ValidateSet('native.clip','native.srez')][string]$Id,[bool]$Enable,[string]$Label) {
    $flag=Join-Path $env:LOCALAPPDATA "native/components/$Id.off"
    if ((Test-Path -LiteralPath $flag -PathType Leaf) -ne $Enable) { throw 'Fixture requires an actual state transition' }
    Focus-HubLink $Hub
    $Hub.Shell.SendKeys('{ESC}')
    $Hub.Shell.SendKeys('^f')
    $Hub.Shell.SendKeys($Id)
    Start-Sleep -Milliseconds 450
    $p=Get-HubOrigin $Hub
    Save-HubLinkFrame $Hub "$Label-row"
    # Same row geometry as Hub's installed Shell fixture. Right-click the matched
    # row rather than enter any command/IPC or imitate the app's .off operation.
    if (![NativeHubLinkQa]::SetCursorPos($p.X+412,$p.Y+229)) { throw 'Cannot move onto the matching row' }
    [NativeHubLinkQa]::mouse_event(8,0,0,0,[UIntPtr]::Zero)
    [NativeHubLinkQa]::mouse_event(16,0,0,0,[UIntPtr]::Zero)
    Start-Sleep -Milliseconds 175
    # Normal shared Menu keyboard path. Link is directly above the final Remove
    # item when the verified, idle installed-package card is open.
    $Hub.Shell.SendKeys('{END}{UP}')
    Start-Sleep -Milliseconds 175
    Save-HubLinkFrame $Hub "$Label-menu"
    $Hub.Shell.SendKeys('{ENTER}')
    Wait-ForHubUi { (Test-Path -LiteralPath $flag -PathType Leaf) -eq (!$Enable) } "Hub menu did not turn integration on=$Enable"
    Start-Sleep -Milliseconds 600
    Save-HubLinkFrame $Hub "$Label-status"
}

param([Parameter(Mandatory=$true)][string]$Binary,[Parameter(Mandatory=$true)][string]$Output,[switch]$CompareFocus)
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'Disposable fixture only' }
Add-Type -AssemblyName System.Drawing,System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SrezSettingsProbe {
  [StructLayout(LayoutKind.Sequential)] public struct Point { public int X,Y; }
  [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left,Top,Right,Bottom; }
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags,uint dx,uint dy,uint data,UIntPtr extra);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h,ref Point p);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h,out Rect r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h,out Rect r);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr h,uint m,IntPtr w,IntPtr l,uint flags,uint timeout,out IntPtr r);
  [DllImport("user32.dll")] static extern int GetWindowRgn(IntPtr h,IntPtr region);
  [DllImport("gdi32.dll")] static extern IntPtr CreateRectRgn(int x1,int y1,int x2,int y2);
  [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr h);
  [DllImport("dwmapi.dll",EntryPoint="DwmGetWindowAttribute")]
  public static extern int DwmCorner(IntPtr h,uint a,out int v,uint size);
  public static int Region(IntPtr h) {
    var r=CreateRectRgn(0,0,1,1);
    try { return GetWindowRgn(h,r); } finally { DeleteObject(r); }
  }
  public static int Hit(IntPtr h,int x,int y) {
    IntPtr result;
    var l = (IntPtr)(((y & 0xFFFF) << 16) | (x & 0xFFFF));
    if (SendMessageTimeoutW(h,0x84,IntPtr.Zero,l,2,2000,out result)==IntPtr.Zero)
      throw new InvalidOperationException("WM_NCHITTEST timed out");
    return result.ToInt32();
  }
}
'@
[void][SrezSettingsProbe]::SetProcessDPIAware()
$null = New-Item -ItemType Directory -Force $Output
$profile = (New-Item -ItemType Directory -Force (Join-Path $env:RUNNER_TEMP 'srez-settings-profile')).FullName
$config = Join-Path $profile 'Srez\settings.json'
$paper = New-Object System.Windows.Forms.Form
$p = $null
function Fps-Is([int]$fps) {
  try { return (Get-Content -Raw -LiteralPath $config | ConvertFrom-Json).fps -eq $fps } catch { return $false }
}
function Wait-Until([scriptblock]$check,[string]$why) {
  for ($i=0; $i -lt 100; $i++) {
    if (& $check) { return }
    Start-Sleep -Milliseconds 100
  }
  throw $why
}
function Key([string]$keys) {
  if ([SrezSettingsProbe]::GetForegroundWindow() -ne $h) { throw 'Srez settings lost keyboard focus' }
  [Windows.Forms.SendKeys]::SendWait($keys)
  Start-Sleep -Milliseconds 125
}
function Capture-Window([string]$name) {
  $r = New-Object SrezSettingsProbe+Rect
  if (![SrezSettingsProbe]::GetWindowRect($h,[ref]$r)) { throw 'No Settings bounds' }
  $margin = 6
  $bmp = [Drawing.Bitmap]::new($r.Right-$r.Left+2*$margin,$r.Bottom-$r.Top+2*$margin)
  $g = [Drawing.Graphics]::FromImage($bmp)
  try {
    $g.CopyFromScreen($r.Left-$margin,$r.Top-$margin,0,0,$bmp.Size)
    $bmp.Save((Join-Path $Output $name),[Drawing.Imaging.ImageFormat]::Png)
  } finally { $g.Dispose(); $bmp.Dispose() }
}
try {
  $paper.ShowInTaskbar = $false
  $paper.FormBorderStyle = 'None'
  $paper.StartPosition = 'Manual'
  $paper.BackColor = [Drawing.Color]::FromArgb(246,30,192)
  $paper.Bounds = [Windows.Forms.Screen]::FromPoint([Windows.Forms.Cursor]::Position).Bounds
  $paper.Show()
  [Windows.Forms.Application]::DoEvents()
  $info = [Diagnostics.ProcessStartInfo]::new()
  $info.FileName = (Resolve-Path $Binary).Path
  $info.Arguments = '--settings'
  $info.UseShellExecute = $false
  $info.EnvironmentVariables['LOCALAPPDATA'] = $profile
  $info.EnvironmentVariables['APPDATA'] = $profile
  $p = [Diagnostics.Process]::Start($info)
  Wait-Until {
    $p.Refresh()
    if ($p.HasExited) { throw "Srez exited: $($p.ExitCode)" }
    $p.MainWindowHandle -ne [IntPtr]::Zero -and ($p.MainWindowTitle -like '*Настройки*')
  } 'No real Srez settings window'
  $h = $p.MainWindowHandle
  Wait-Until { [void][SrezSettingsProbe]::SetForegroundWindow($h); [SrezSettingsProbe]::GetForegroundWindow() -eq $h } 'Settings not in foreground'
  Wait-Until { Fps-Is 30 } 'No default FPS in isolated settings fixture'
  if ([SrezSettingsProbe]::Region($h) -ne 0) { throw 'Settings unexpectedly uses a custom window region' }
  [int]$corner = -1
  $hr = [SrezSettingsProbe]::DwmCorner($h,33,[ref]$corner,4)
  if (![Windows.Forms.SystemInformation]::HighContrast) {throw 'Expected high-contrast mode, checked inside actual Settings interaction'}
  if ($hr -ne 0 -or $corner -ne 0) {throw "Expected system default high-contrast corner 0; got $corner, HRESULT $hr"}
  if ($hr -ne 0 -and $hr -ne -2147024809) { throw "DWM corner query failed: $hr" }
  $p0 = New-Object SrezSettingsProbe+Point
  $r = New-Object SrezSettingsProbe+Rect
  if (![SrezSettingsProbe]::ClientToScreen($h,[ref]$p0) -or ![SrezSettingsProbe]::GetClientRect($h,[ref]$r)) { throw 'Missing client rect' }
  $xTitle = $p0.X + [int]($r.Right * 0.53)
  $xClose = $p0.X + [int]($r.Right * 584 / 608)
  $yTitle = $p0.Y + [int]($r.Bottom * 20 / 440)
  if ([SrezSettingsProbe]::Hit($h,$xTitle,$yTitle) -ne 2 -or [SrezSettingsProbe]::Hit($h,$xClose,$yTitle) -ne 1) {
    throw 'Caption drag or close-button client hit was lost'
  }
  Write-Host "native hit-test: caption=2 close=1 custom region=none, DWM GET HRESULT=$hr corner=$corner"
  Key '{TAB}'
  Key '{TAB}'
  Key '{ENTER}'  # Video tab
  1..4 | ForEach-Object { Key '{TAB}' }
  Key ' '
  Wait-Until { Fps-Is 60 } 'Tab + Enter + Space did not persist 60 FPS'
  Capture-Window 'srez-settings-video-focus-60-raw.png'
  Key '+{TAB}'
  Key '{ENTER}'
  Wait-Until { Fps-Is 30 } 'Shift+Tab + Enter did not return to 30 FPS'
  Capture-Window 'srez-settings-video-focus-30-raw.png'
  if ($CompareFocus) {
    $rect = New-Object SrezSettingsProbe+Rect
    if (![SrezSettingsProbe]::GetWindowRect($h,[ref]$rect)) { throw 'No settings rectangle' }
    [ordered]@{ clientX=$p0.X-$rect.Left+6; clientY=$p0.Y-$rect.Top+6;
      width=$r.Right; height=$r.Bottom; dpi=[SrezSettingsProbe]::GetDpiForWindow($h);
      installedSha=(Get-FileHash -LiteralPath $Binary).Hash } |
        ConvertTo-Json | Set-Content -Encoding UTF8 (Join-Path $Output 'geometry.json')
    # Click the option that is already selected. Its only persistent visual change should
    # be dismissing keyboard focus. Park the pointer on an inactive part of the window.
    [Windows.Forms.Cursor]::Position=[Drawing.Point]::new(
      $p0.X+[int]($r.Right*461/608),$p0.Y+[int]($r.Bottom*188/440))
    [SrezSettingsProbe]::mouse_event(2,0,0,0,[UIntPtr]::Zero)
    [SrezSettingsProbe]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
    [Windows.Forms.Cursor]::Position=[Drawing.Point]::new(
      $p0.X+[int]($r.Right*355/608),$p0.Y+[int]($r.Bottom*60/440))
    Start-Sleep -Milliseconds 350
    if (!(Fps-Is 30) -or [SrezSettingsProbe]::GetForegroundWindow() -ne $h) { throw 'Mouse activation changed selection or foreground' }
    Capture-Window 'srez-settings-video-pointer-30-raw.png'
  }
  Key '{ESC}'
  Wait-Until { !$p.HasExited -and ![SrezSettingsProbe]::IsWindowVisible($h) } 'Escape did not close Settings while leaving the app alive'
  Write-Host 'PASS: Tab→Video, Space→60 FPS, Shift+Tab+Enter→30 FPS, Escape hid settings and Srez stayed running.'
} finally {
  if ($p -and !$p.HasExited) { Stop-Process -Id $p.Id }
  if ($p) { $p.Dispose() }
  $paper.Dispose()
}

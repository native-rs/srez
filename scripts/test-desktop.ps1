param(
    [Parameter(Mandatory = $true)][string]$Package,
    [string]$Replacement,
    [string]$Screenshots,
    [string]$Setup,
    [string]$SelectionReport
)
$ErrorActionPreference = 'Stop'

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -ReferencedAssemblies System.Windows.Forms.dll, System.Drawing.dll -TypeDefinition @'
using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

public sealed class SrezFixture : Form
{
    volatile int clicks;
    int offset;
    int motion;
    System.Windows.Forms.Timer animation;
    public int Clicks { get { return clicks; } }

    protected override void OnMouseDown(MouseEventArgs e)
    {
        clicks++;
        Invalidate();
        base.OnMouseDown(e);
    }

    protected override void OnMouseWheel(MouseEventArgs e)
    {
        offset = Math.Max(0, Math.Min(770, offset - e.Delta * 3 / 4));
        Invalidate();
        base.OnMouseWheel(e);
    }

    Image desktop;
    public void ShowSample(string path)
    {
        Invoke((Action)(() => {
            if (desktop != null) desktop.Dispose();
            desktop = String.IsNullOrEmpty(path) ? null : Image.FromFile(path);
            Refresh();
        }));
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        if (desktop != null)
        {
            e.Graphics.DrawImage(desktop, ClientRectangle);
            return;
        }
        e.Graphics.Clear(clicks % 2 == 0 ? Color.WhiteSmoke : Color.Lavender);
        for (int i = 0; i < 72; i++)
        {
            int y = i * 27 - offset;
            if (y < -28 || y >= ClientSize.Height) continue;
            e.Graphics.DrawLine(Pens.Silver, 0, y + 24, ClientSize.Width, y + 24);
            e.Graphics.DrawString("Order " + (i * 19343 + 701), Font, Brushes.Black, 150, y + 4);
            e.Graphics.DrawString("Total " + (i * i * 167 + 977), Font, Brushes.Black, 320, y + 4);
            e.Graphics.DrawString("Reference " + (i * 819 + 1171), Font, Brushes.Black, 463, y + 4);
        }
        if (animation != null && animation.Enabled)
            e.Graphics.FillRectangle(Brushes.Teal, 218 + motion * 9, 270, 27, 21);
    }

    public void Animate(bool enabled)
    {
        BeginInvoke((Action)(() =>
        {
            if (animation == null)
            {
                animation = new System.Windows.Forms.Timer { Interval = 70 };
                animation.Tick += (s, e) => { motion = (motion + 1) % 18; Invalidate(); };
            }
            animation.Enabled = enabled;
            Invalidate();
        }));
    }

    public static SrezFixture Run()
    {
        var ready = new ManualResetEvent(false);
        var fixture = new SrezFixture();
        var thread = new Thread(() =>
        {
            fixture.StartPosition = FormStartPosition.Manual;
            fixture.Bounds = Screen.PrimaryScreen.Bounds;
            fixture.FormBorderStyle = FormBorderStyle.None;
            fixture.DoubleBuffered = true;
            fixture.Shown += (s, e) => { fixture.Activate(); ready.Set(); };
            Application.Run(fixture);
        });
        thread.IsBackground = true;
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
        if (!ready.WaitOne(5000)) throw new InvalidOperationException("Fixture window did not appear.");
        return fixture;
    }
}

public static class SrezDesktop
{
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern IntPtr OpenInputDesktop(uint flags, bool inherit, uint access);
    [DllImport("user32.dll")] public static extern bool CloseDesktop(IntPtr desktop);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string cls, string name);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd, out R rect);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true, ExactSpelling = true)]
    private static extern IntPtr SendMessageTimeoutW(IntPtr hwnd, uint msg, UIntPtr w, string value,
        uint flags, uint timeout, out UIntPtr result);
    public static bool Key(IntPtr window, uint key)
    {
        return PostMessage(window, 0x0100, new UIntPtr(key), IntPtr.Zero);
    }
    public static bool PressEnter(IntPtr window)
    {
        return PostMessage(window, 0x0100, new UIntPtr(13u), IntPtr.Zero);
    }
    public static void NotifyTheme(IntPtr window)
    {
        UIntPtr result;
        if (SendMessageTimeoutW(window, 0x001A, UIntPtr.Zero, "ImmersiveColorSet", 2, 5000, out result) == IntPtr.Zero)
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
    }
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint msg, UIntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern uint GetClipboardSequenceNumber();
    [DllImport("user32.dll")] static extern bool OpenClipboard(IntPtr owner);
    [DllImport("user32.dll")] static extern bool CloseClipboard();
    [DllImport("user32.dll")] static extern IntPtr GetClipboardData(uint format);
    [DllImport("kernel32.dll")] static extern IntPtr GlobalLock(IntPtr data);
    [DllImport("kernel32.dll")] static extern bool GlobalUnlock(IntPtr data);
    [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr window);
    [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr window, IntPtr context);
    [DllImport("gdi32.dll")] static extern bool BitBlt(IntPtr dest, int dx, int dy, int width, int height, IntPtr source, int sx, int sy, uint operation);
    [StructLayout(LayoutKind.Sequential)] struct R { public int Left, Top, Right, Bottom; }
    public static Rectangle Bounds(IntPtr window)
    {
        R rect;
        if (!GetWindowRect(window, out rect)) return Rectangle.Empty;
        return Rectangle.FromLTRB(rect.Left, rect.Top, rect.Right, rect.Bottom);
    }
    public static IntPtr Window(string id)
    {
        string prefix = "\u0421\u0440\u0435\u0437 \u00b7 ";
        string title;
        switch (id)
        {
            case "overlay": title = prefix + "\u0417\u0430\u0445\u0432\u0430\u0442"; break;
            case "settings": title = prefix + "\u041d\u0430\u0441\u0442\u0440\u043e\u0439\u043a\u0438"; break;
            case "recorder": title = prefix + "\u0417\u0430\u043f\u0438\u0441\u044c"; break;
            case "preview": title = prefix + "\u0412\u0438\u0434\u0435\u043e"; break;
            case "pin": title = prefix + "\u0417\u0430\u043a\u0440\u0435\u043f\u043b\u0451\u043d\u043d\u044b\u0439 \u0441\u043d\u0438\u043c\u043e\u043a"; break;
            default: title = "SrezService"; break;
        }
        return FindWindow("SrezWindow", title);
    }
    public static void Click(int x, int y)
    {
        SetCursorPos(x, y);
        Thread.Sleep(45);
        mouse_event(2, 0, 0, 0, UIntPtr.Zero);
        Thread.Sleep(40);
        mouse_event(4, 0, 0, 0, UIntPtr.Zero);
    }
    public static void Drag(int left, int top, int right, int bottom)
    {
        SetCursorPos(left, top);
        Thread.Sleep(45);
        mouse_event(2, 0, 0, 0, UIntPtr.Zero);
        Thread.Sleep(45);
        SetCursorPos(right, bottom);
        Thread.Sleep(80);
        mouse_event(4, 0, 0, 0, UIntPtr.Zero);
    }
    // Sample a blank patch of the fixture *before* mouse-up. A single jump
    // followed by a correct clipboard image would not catch stale drag frames.
    public static void CheckLargeSelection(Rectangle screen)
    {
        int left = screen.Left + 22, top = screen.Top + 85;
        int right = screen.Right - 30, bottom = screen.Bottom - 30;
        int x = right - 40, y = screen.Top + screen.Height / 2 / 27 * 27 + 12;
        SetCursorPos(left, top);
        Thread.Sleep(60);
        mouse_event(2, 0, 0, 0, UIntPtr.Zero);
        try {
            Thread.Sleep(60);
            for (int pass = 0; pass < 3; pass++) {
                int start = pass == 0 ? left : pass == 1 ? right : right - 100;
                int end = pass == 1 ? right - 100 : right;
                for (int i = 1; i <= 20; i++) {
                    SetCursorPos(start + (end - start) * i / 20,
                        pass == 0 ? top + (bottom - top) * i / 20 : bottom);
                    Thread.Sleep(8);
                }
                bool inside = pass != 1;
                if (!SpinWait.SpinUntil(() => (Pixel(x, y).R > 175) == inside, 2000))
                    throw new InvalidOperationException("Stale selection before mouse-up, pass " + pass);
            }
        }
        finally { mouse_event(4, 0, 0, 0, UIntPtr.Zero); }
    }


    // Measures input-to-visible-feedback, not display FPS. Pointer stays down throughout.
    // Probe a flat synthetic patch in alternating dim/selected states to reject stale paints.
    public static double[] TimeHeldEdge(Rectangle screen)
    {
        int left = screen.Left + 22, top = screen.Top + 85;
        int right = screen.Right - 30, bottom = screen.Bottom - 30;
        int x = right - 40, y = screen.Top + screen.Height / 2 / 27 * 27 + 12;
        var samples = new double[26];
        if (!SetCursorPos(left,top)) throw new InvalidOperationException("No desktop pointer");
        Thread.Sleep(60); mouse_event(2,0,0,0,UIntPtr.Zero);
        try {
            Thread.Sleep(70);
            if (!SetCursorPos(right - 100, bottom)) throw new InvalidOperationException("Cannot expand rectangle");
            if (!SpinWait.SpinUntil(() => Pixel(x,y).R < 175, 2000)) throw new Exception("Probe not dim at initial edge");
            Thread.Sleep(120);
            for (int i=0; i<samples.Length; i++) {
                bool inside = (i % 2 == 0);
                if ((Pixel(x,y).R > 175) == inside) throw new Exception("Invalid transition baseline");
                var watch = System.Diagnostics.Stopwatch.StartNew();
                if (!SetCursorPos(inside ? right : right-100, bottom)) throw new Exception("No pointer");
                while ((Pixel(x,y).R > 175) != inside) {
                    if (watch.ElapsedMilliseconds >= 2000) throw new Exception("Stale edge before mouse up");
                    Thread.Sleep(1);
                }
                samples[i]=watch.Elapsed.TotalMilliseconds;
                Thread.Sleep(12);
            }
            // Final rectangle is deliberately large and known: check the resulting clipboard dimensions.
            if (!SetCursorPos(right,bottom) || !SpinWait.SpinUntil(() => Pixel(x,y).R > 175,2000))
                throw new Exception("Final edge did not arrive");
        } finally { mouse_event(4,0,0,0,UIntPtr.Zero); }
        return samples;
    }

    public static int[] Image()
    {
        if (!OpenClipboard(IntPtr.Zero)) return null;
        try
        {
            IntPtr data = GetClipboardData(8);
            if (data == IntPtr.Zero) return null;
            IntPtr info = GlobalLock(data);
            if (info == IntPtr.Zero) return null;
            try
            {
                int w = Marshal.ReadInt32(info, 4), h = Math.Abs(Marshal.ReadInt32(info, 8));
                int hash = 17;
                for (int i = 0; i < w * h; i++) hash = unchecked(hash * 31 + Marshal.ReadInt32(info, 40 + i * 4));
                return new[] {w, h, hash};
            }
            finally { GlobalUnlock(data); }
        }
        finally { CloseClipboard(); }
    }
    public static void Save(Rectangle area, string path)
    {
        using (var bmp = new Bitmap(area.Width, area.Height))
        using (var g = Graphics.FromImage(bmp))
        {
            g.CopyFromScreen(area.Location, Point.Empty, area.Size, CopyPixelOperation.SourceCopy);
            bmp.Save(path, System.Drawing.Imaging.ImageFormat.Png);
        }
    }
    public static Color Pixel(int x, int y)
    {
        using (var bmp = new Bitmap(1, 1))
        using (var g = Graphics.FromImage(bmp))
        {
            IntPtr source = GetDC(IntPtr.Zero), dest = g.GetHdc();
            try { BitBlt(dest, 0, 0, 1, 1, source, x, y, 0x40cc0020); }
            finally { g.ReleaseHdc(dest); ReleaseDC(IntPtr.Zero, source); }
            return bmp.GetPixel(0, 0);
        }
    }
}
'@

function Wait-Until($description, [scriptblock]$condition, $timeout = 15) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        if (& $condition) { return }
        Start-Sleep -Milliseconds 100
    } while ($clock.Elapsed.TotalSeconds -lt $timeout)
    throw "Desktop check failed: $description"
}
function Get-Window($name) { [SrezDesktop]::Window($name) }
function Visible($name) { [SrezDesktop]::IsWindowVisible((Get-Window $name)) }
function Message($window, $code) {
    if (![SrezDesktop]::PostMessage($window, $code, [UIntPtr]::Zero, [IntPtr]::Zero)) {
        throw "Cannot post message $code to $window"
    }
}
function Test-WindowTheme([IntPtr]$Handle, [string]$Name) {
    if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted') { return }
    $key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
    $property = 'AppsUseLightTheme'
    $old = Get-ItemPropertyValue $key $property -ErrorAction SilentlyContinue
    if (!(Test-Path $key)) { New-Item $key -Force | Out-Null }
    $box = [SrezDesktop]::Bounds($Handle)
    try {
        foreach ($mode in @(0,1)) {
            New-ItemProperty $key -Name $property -Value $mode -PropertyType DWord -Force | Out-Null
            [SrezDesktop]::NotifyTheme($Handle)
            # (11,70) is on the settings tab strip (field), but on paper in Setup.
            $value = if ($Name -eq 'setup') {
                if ($mode) { 255 } else { 28 }
            } else {
                if ($mode) { 243 } else { 32 }
            }
            $theme = if ($mode) { 'light' } else { 'dark' }
            Wait-Until "$Name switches to $theme" {
                $c = [SrezDesktop]::Pixel($box.X + 11, $box.Y + 70)
                ($c.R -eq $value) -and ($c.G -eq $value) -and ($c.B -eq $value)
            }
            Save-View "$Name-$theme" $box
        }
        Write-Host "$Name changed to dark and light without a restart."
    } finally {
        if ($null -eq $old) { Remove-ItemProperty $key $property -ErrorAction SilentlyContinue }
        else { New-ItemProperty $key -Name $property -Value $old -PropertyType DWord -Force | Out-Null }
        [SrezDesktop]::NotifyTheme($Handle)
    }
}
function Test-SetupWindow {
    if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'Requires isolated hosted Windows.' }
    $exe = Join-Path $env:LOCALAPPDATA 'Programs\Srez\Srez.exe'
    if (Test-Path -LiteralPath $exe) { throw 'Expected a clean machine' }
    $wizard = Start-Process $Setup -PassThru
    try {
        Wait-Until 'setup opens' { $wizard.Refresh(); $wizard.MainWindowHandle -ne [IntPtr]::Zero }
        $window = $wizard.MainWindowHandle
        Test-WindowTheme $window 'setup'
        if (![SrezDesktop]::PressEnter($window)) { throw 'Enter failed' }
        Wait-Until 'setup places application' { Test-Path -LiteralPath $exe } 60
        Wait-Until 'install record appears' { Test-Path 'HKCU:\Software\Srez\Install' } 30
        Start-Sleep -Seconds 3
        Save-View 'setup-complete' ([SrezDesktop]::Bounds($window))
        Wait-Until 'setup closes after installation' {
            if (!$wizard.HasExited) { [void]$wizard.CloseMainWindow() }
            $wizard.HasExited
        }
        if ($wizard.ExitCode -ne 0) { throw 'Setup failed' }
        if ((Get-FileHash $exe).Hash -ne (Get-FileHash $binary.FullName).Hash) { throw 'Embedded MSI mismatch' }
        $version = (Get-Content 'release-version' -Raw).Trim()
        $heading = Get-Content (Join-Path (Split-Path $exe) 'Readme.txt') -First 1
        if (!$heading.Contains(" $version ")) { throw 'Installed help has the wrong version' }
        $remove = Start-Process msiexec.exe -ArgumentList "/x `"$Package`" /qn /norestart" -PassThru -Wait
        if ($remove.ExitCode -notin 0,3010 -or (Test-Path $exe)) { throw 'Removal failed' }
        Write-Host 'EXE wizard installation, binary check and removal passed.'
    } finally {
        if (!$wizard.HasExited) { [void]$wizard.CloseMainWindow() }
        $wizard.Dispose()
    }
}
function Start-Capture {
    [void][SrezDesktop]::SetCursorPos($sx + 100, $sy + 180)
    Message $service 32779
    Wait-Until 'capture overlay opens' { Visible 'overlay' }
}
function Select-Mode($buttonX, $toolbarWidth = 360, $toolbarY = 35) {
    $left = [int][Math]::Floor(($screen.Width - $toolbarWidth) / 2)
    [SrezDesktop]::Click($sx + $left + $buttonX, $sy + $toolbarY)
    Start-Sleep -Milliseconds 200
}
function Select-Area { [SrezDesktop]::Drag($left, $top, $right, $bottom) }
function Save-View($name, [Drawing.Rectangle]$bounds) {
    if (!$Screenshots) { return }
    Start-Sleep -Milliseconds 140
    [SrezDesktop]::Save($bounds, (Join-Path $Screenshots "$name.png"))
}
function Test-GreenPixel($x, $y) {
    $pixel = [SrezDesktop]::Pixel($x, $y)
    ($pixel.G - $pixel.R -gt 35) -and ($pixel.G - $pixel.B -gt 20)
}
function Get-Image([uint32]$since) {
    Wait-Until 'clipboard updates with an image' {
        ([SrezDesktop]::GetClipboardSequenceNumber() -ne $since) -and $null -ne [SrezDesktop]::Image()
    }
    [SrezDesktop]::Image()
}
function Recorder-Visible { Visible 'recorder' }
function Readable-Length($file) {
    try {
        $stream = [IO.File]::Open($file, 'Open', 'Read', 'ReadWrite')
        try { $stream.Length } finally { $stream.Dispose() }
    } catch [IO.IOException] {
        0
    }
}

[void][SrezDesktop]::SetProcessDPIAware()
$inputDesktop = [SrezDesktop]::OpenInputDesktop(0, $false, 0x101)
if ($inputDesktop -eq [IntPtr]::Zero) {
    if ($env:RUNNER_ENVIRONMENT -eq 'github-hosted') { throw 'Hosted runner has no interactive desktop' }
    Write-Host 'Desktop smoke skipped: no interactive input desktop.'
    exit 0
}
[void][SrezDesktop]::CloseDesktop($inputDesktop)
$screen = [Windows.Forms.Screen]::PrimaryScreen.Bounds
$sx = $screen.X
$sy = $screen.Y
if ($screen.Width -lt 800 -or $screen.Height -lt 640 -or ![SrezDesktop]::SetCursorPos($sx + 5, $sy + 5)) {
    if ($env:RUNNER_ENVIRONMENT -eq 'github-hosted') { throw 'Hosted runner has no interactive desktop' }
    Write-Host 'Desktop smoke skipped: no usable 800x640 desktop.'
    exit 0
}
if ($Screenshots) { New-Item -ItemType Directory -Force $Screenshots | Out-Null }
$left = $sx + 120
$top = $sy + 188
$right = $sx + 664
$bottom = $sy + 424

$root = Join-Path $env:TEMP ('srez-desktop-' + [guid]::NewGuid())
New-Item -ItemType Directory $root | Out-Null
$local = $env:LOCALAPPDATA
$app = $null
try {
    # Resolve mixed separators before passing a filename to the native msiexec argument parser.
    $Package = (Get-Item -LiteralPath $Package -ErrorAction Stop).FullName
    $msiArguments = "/a `"$Package`" /qn TARGETDIR=`"$root`" /l*v `"$root\extract.log`""
    $extract = Start-Process msiexec.exe -ArgumentList $msiArguments -Wait -PassThru
    if ($extract.ExitCode -notin 0, 3010) {
        Write-Host "MSI: $Package; size=$((Get-Item -LiteralPath $Package).Length)"
        if (Test-Path "$root\extract.log") { Get-Content "$root\extract.log" -Tail 35 | Write-Host }
        throw "Extracting MSI failed: $($extract.ExitCode)"
    }
    $binary = Get-ChildItem $root -Recurse -Filter 'Srez.exe' | Select-Object -First 1
    if (!$binary) { throw 'Srez.exe is missing from package.' }
    if ($Setup) { Test-SetupWindow }
    if ($Replacement) {
        Copy-Item -LiteralPath (Resolve-Path -LiteralPath $Replacement) -Destination $binary.FullName -Force
    }
    $env:LOCALAPPDATA = Join-Path $root 'profile'
    $profileDir = Join-Path $env:LOCALAPPDATA 'Srez'
    $videos = Join-Path $root 'recordings'
    New-Item -ItemType Directory $profileDir, $videos | Out-Null
    @{
        default_mode = 'Shot'; remember_mode = $false; take_snipping_shortcut = $false
        fps = 30; cursor = $false; mic = $false; sound = $false; folder = $videos
    } | ConvertTo-Json | Set-Content -Encoding ASCII (Join-Path $profileDir 'settings.json')
    $fixture = [SrezFixture]::Run()
    $app = Start-Process $binary.FullName -PassThru
    Wait-Until 'Srez service window exists' { (Get-Window 'service') -ne [IntPtr]::Zero }
    $service = Get-Window 'service'
    if ($SelectionReport) {
        if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows') { throw 'Synthetic timing fixture requires a disposable Windows desktop' }
        $before = [SrezDesktop]::GetClipboardSequenceNumber()
        # Enter through the supported public capture route, not a private WM message.
        $activate = Start-Process $binary.FullName -ArgumentList '--native-capture' -Wait -PassThru
        if ($activate.ExitCode) { throw "Capture entry point exited $($activate.ExitCode)" }
        Wait-Until 'public capture command shows overlay' { Visible 'overlay' }
        $times = [SrezDesktop]::TimeHeldEdge($screen)
        $large = Get-Image $before
        if ($large[0] -ne ($screen.Width-52) -or $large[1] -ne ($screen.Height-115)) { throw 'Mouse-up rectangle differs from observed edge' }
        $measured = @($times | Select-Object -Skip 2 | Sort-Object)
        $median = ($measured[11]+$measured[12])/2
        $result = [ordered]@{packageSha256=(Get-FileHash $Package).Hash; exeSha256=(Get-FileHash $binary.FullName).Hash; exeVersion=$binary.VersionInfo.FileVersion; os=[Environment]::OSVersion.Version.ToString(); desktop=@($screen.Width,$screen.Height); selection=@($large[0],$large[1]); measured=24; discardedWarmup=2; p50ms=$median; p95ms=$measured[22]; maxMs=$measured[23]; chronologicalMs=@($times); metric='pointer move to observed edge under held button on synthetic desktop, includes pixel probe/timer; not display FPS' }
        $result | ConvertTo-Json | Set-Content -Encoding UTF8 $SelectionReport
        Write-Host "Held near-fullscreen edge $($large[0])x$($large[1]): median=$median ms, p95=$($measured[22]) ms"
        return
    }
    Message $service 32780
    Wait-Until 'settings opens' { Visible 'settings' }
    $settings = [SrezDesktop]::Bounds((Get-Window 'settings'))
    $settingsScale = $settings.Width / 608.0
    Save-View 'settings-capture' $settings
    [SrezDesktop]::Click($settings.X + 460 * $settingsScale, $settings.Y + 242 * $settingsScale)
    Wait-Until 'video mode is selected directly' {
        (Get-Content (Join-Path $profileDir 'settings.json') -Raw | ConvertFrom-Json).default_mode -eq 'Video'
    }
    [SrezDesktop]::Click($settings.X + 290 * $settingsScale, $settings.Y + 242 * $settingsScale)
    Wait-Until 'screenshot mode is selected directly' {
        (Get-Content (Join-Path $profileDir 'settings.json') -Raw | ConvertFrom-Json).default_mode -eq 'Shot'
    }
    [SrezDesktop]::Click($settings.X + 173 * $settingsScale, $settings.Y + 70 * $settingsScale)
    Save-View 'settings-video' $settings
    Test-WindowTheme (Get-Window 'settings') 'settings-video'
    [SrezDesktop]::Click($settings.X + 564 * $settingsScale, $settings.Y + 296 * $settingsScale)
    Wait-Until 'system sound control on the recording tab persists' {
        $settingsFile = Join-Path $profileDir 'settings.json'
        (Get-Content $settingsFile -Raw | ConvertFrom-Json).sound -eq $true
    }
    [SrezDesktop]::Click($settings.X + 564 * $settingsScale, $settings.Y + 296 * $settingsScale)
    Wait-Until 'system sound setting switches back' {
        (Get-Content (Join-Path $profileDir 'settings.json') -Raw | ConvertFrom-Json).sound -eq $false
    }
    [SrezDesktop]::Click($settings.X + 276 * $settingsScale, $settings.Y + 70 * $settingsScale)
    Save-View 'settings-windows' $settings
    Message (Get-Window 'settings') 16
    Wait-Until 'settings closes' { !(Visible 'settings') }

    $before = [SrezDesktop]::GetClipboardSequenceNumber()
    Start-Capture
    [SrezDesktop]::CheckLargeSelection($screen)
    $large = Get-Image $before
    if ($large[0] -ne ($screen.Width - 52) -or $large[1] -ne ($screen.Height - 115)) {
        throw 'Final large selection differs from the mouse-up coordinates.'
    }
    Wait-Until 'large capture closes' { !(Visible 'overlay') }
    Write-Host "Large selection ($($screen.Width)x$($screen.Height)): expansion, shrink and re-expansion passed."

    $before = [SrezDesktop]::GetClipboardSequenceNumber()
    Start-Capture
    $toolbarRegion = [Drawing.Rectangle]::new($sx + [int](($screen.Width - 360) / 2) - 13, $sy + 3, 386, 66)
    Save-View 'capture' $toolbarRegion
    Select-Area
    $shot = Get-Image $before
    if ($shot[0] -ne ($right - $left) -or $shot[1] -ne ($bottom - $top)) { throw 'Wrong screenshot dimensions.' }
    Message $service 32784
    Wait-Until 'snapshot pins' { Visible 'pin' }
    $pin = [SrezDesktop]::Bounds((Get-Window 'pin'))
    Save-View 'pin' $pin
    [SrezDesktop]::Click($pin.X + 103, $pin.Bottom - 19)
    Message (Get-Window 'pin') 16
    Wait-Until 'pin closes' { !(Visible 'pin') }

    $before = [SrezDesktop]::GetClipboardSequenceNumber()
    Start-Capture
    if (![SrezDesktop]::Key((Get-Window 'overlay'), 82)) { throw 'Cannot send capture shortcut' }
    $repeat = Get-Image $before
    if ($repeat[0] -ne $shot[0] -or $repeat[1] -ne $shot[1]) { throw 'Repeat capture dimensions changed.' }

    $before = [SrezDesktop]::GetClipboardSequenceNumber()
    Start-Capture
    Select-Mode 50
    Select-Area
    $panelX = [int](($left + $right - 526) / 2)
    $panelY = $bottom + 13
    Save-View 'editor' ([Drawing.Rectangle]::new($left - 24, $top - 101, 592, $panelY - $top + 169))
    [SrezDesktop]::Click($panelX + 342, $panelY + 22)
    Start-Sleep -Milliseconds 250
    Save-View 'photo-preview' ([Drawing.Rectangle]::new($sx + ($screen.Width - 500) / 2, $sy + ($screen.Height - 388) / 2, 500, 388))
    [SrezDesktop]::Click($sx + $screen.Width / 2 - 20, $sy + $screen.Height / 2 + 152)
    # Open brush settings directly with the left-click chevron. Both the
    # compact toolbar and its settings must work at the point drawn on screen.
    $menuX = [Math]::Max($screen.Left, [Math]::Min($panelX + 81 - 143, $screen.Right - 286))
    $menuY = $panelY + 44 + 7
    if ($menuY + 189 -gt $screen.Bottom) { $menuY = $panelY - 7 - 189 }
    [SrezDesktop]::Click($panelX + 81, $panelY + 22)
    Wait-Until 'brush settings open by left click' { Test-GreenPixel ($menuX + 91) ($menuY + 134) }
    [SrezDesktop]::Click($menuX + 43, $menuY + 77) # Marker, second row.
    [SrezDesktop]::Click($menuX + 91, $menuY + 134)
    [SrezDesktop]::Click($menuX + 211, $menuY + 163) # Wider than the default 22 px.
    Save-View 'brush-tools' ([Drawing.Rectangle]::new($menuX, $menuY, 286, 189))
    if (![SrezDesktop]::Key((Get-Window 'overlay'), 27)) { throw 'Escape failed' }
    Wait-Until 'Escape closes only the brush settings' {
        (Visible 'overlay') -and !(Test-GreenPixel ($menuX + 91) ($menuY + 134))
    }

    $strokeLeft = $right - 200
    $strokeRight = $right - 24
    $sampleX = $right - 87
    $firstY = $top + 44
    $arrowY = $top + 116
    $secondY = $top + 186
    [SrezDesktop]::Drag($strokeLeft, $firstY, $strokeRight, $firstY)
    Wait-Until 'chosen Marker draws in green at the configured width' {
        Test-GreenPixel $sampleX ($firstY + 18)
    }
    [SrezDesktop]::Click($panelX + 109, $panelY + 22)
    [SrezDesktop]::Drag($strokeLeft, $arrowY, $strokeRight, $arrowY)
    Wait-Until 'quick arrow keeps its own red color after switching tools' {
        $pixel = [SrezDesktop]::Pixel($sampleX, $arrowY)
        ($pixel.R - $pixel.G -gt 100) -and ($pixel.R - $pixel.B -gt 100)
    }
    if (Test-GreenPixel $sampleX ($arrowY + 18)) { throw 'Quick arrow did not replace Marker.' }
    [SrezDesktop]::Click($panelX + 57, $panelY + 22)
    [SrezDesktop]::Drag($strokeLeft, $secondY, $strokeRight, $secondY)
    Wait-Until 'brush main button remembers Marker and its width' {
        Test-GreenPixel $sampleX ($secondY + 18)
    }
    [SrezDesktop]::Click($panelX + 458, $panelY + 22)
    $edit = Get-Image $before
    if ($edit[0] -ne $shot[0] -or $edit[1] -ne $shot[1] -or $edit[2] -eq $shot[2]) {
        throw 'Annotated export has incorrect dimensions or contains no marks.'
    }

    # Repeat against the mockup landscape in the fixture window, without
    # changing Windows wallpaper or substituting any part of the overlay.
    if ($Screenshots -and $screen.Width -ge 840) {
        try {
            $fixture.ShowSample((Join-Path $PSScriptRoot 'fixtures/landscape.jpg'))
            Start-Sleep -Milliseconds 250
            Start-Capture
            Select-Mode 50
            $cx = $sx + [int]($screen.Width / 2)
            $y = $sy + 164
            [SrezDesktop]::Drag($cx - 382, $y, $cx + 382, $y + 286)
            $bounds = [Drawing.Rectangle]::new($cx - 420, $y - 95, 840, 460)
            Save-View 'landscape' $bounds
            [SrezDesktop]::Click($cx - 154, $y + 321)
            [SrezDesktop]::Drag($cx + 15, $y + 190, $cx + 164, $y + 80)
            Save-View 'arrow' $bounds
            $before = [SrezDesktop]::GetClipboardSequenceNumber()
            if (![SrezDesktop]::PressEnter((Get-Window 'overlay'))) { throw 'Enter failed' }
            $photo = Get-Image $before
            if ($photo[0] -ne 764 -or $photo[1] -ne 286) { throw 'Capture included window chrome' }
        } finally {
            $fixture.ShowSample('')
        }
    }

    Write-Host 'Settings, screenshot, repeat, pin and the left-click Marker + quick arrow workflow passed.'
    Start-Capture
    Select-Mode 141
    Select-Area
    Save-View 'video-tools' ([Drawing.Rectangle]::new($left - 24, $top - 101, 592, $bottom - $top + 182))
    [SrezDesktop]::Click($left + 312, $bottom + 35)
    Wait-Until 'recording bar appears' { Recorder-Visible }
    $fixture.Animate($true)
    $bar = [SrezDesktop]::Bounds((Get-Window 'recorder'))
    Save-View 'recording' $bar
    $region = [Drawing.Rectangle]::FromLTRB($left, $top, $right, $bottom)
    if ($bar.IntersectsWith($region)) { throw 'Recorder controls overlap the recording.' }
    Wait-Until 'outside area dims' { ([SrezDesktop]::Pixel($sx + 35, $top + 25)).R -lt 180 }
    if (([SrezDesktop]::Pixel($right - 5, $bottom - 5)).R -lt 180) { throw 'The recording area is dimmed.' }
    $clicks = $fixture.Clicks
    [SrezDesktop]::Click($left + 205, $top + 80)
    [SrezDesktop]::Click($sx + 35, $top + 25)
    Wait-Until 'both clicks reach the app under the dimmer' { $fixture.Clicks -ge $clicks + 2 }
    $startup = [Diagnostics.Stopwatch]::StartNew()
    do {
        $raw = Get-ChildItem (Join-Path $profileDir 'MediaCache') -Filter '*-raw.mp4' |
            Select-Object -First 1
        $bytes = if ($raw) { Readable-Length $raw.FullName } else { 0 }
        if ($bytes -gt 1024) { break }
        Start-Sleep -Milliseconds 150
    } while ((Recorder-Visible) -and $startup.Elapsed.TotalSeconds -lt 12)
    Write-Host "Live recording file length: directory $($raw.Length), open handle $bytes."
    Start-Sleep -Milliseconds 1200
    if (!(Recorder-Visible) -or (Visible 'preview')) { throw 'A normal click stopped recording.' }
    [SrezDesktop]::Click($bar.X + 175, $bar.Y + 25)
    Wait-Until 'recording preview opens after clicking Stop' { Visible 'preview' } 25
    $fixture.Animate($false)
    $saved = Get-ChildItem $videos -Filter '*.mp4' | Select-Object -First 1
    if (!$saved -or $saved.Length -lt 1024) { throw 'No MP4 after recording.' }
    Wait-Until 'dimmer clears after stop' { ([SrezDesktop]::Pixel($sx + 35, $top + 25)).R -gt 180 }

    $preview = [SrezDesktop]::Bounds((Get-Window 'preview'))
    $scale = $preview.Width / 718.0
    Save-View 'export' $preview
    [SrezDesktop]::Drag($preview.X + 32 * $scale, $preview.Y + 354 * $scale,
        $preview.X + 103 * $scale, $preview.Y + 354 * $scale)
    $before = [SrezDesktop]::GetClipboardSequenceNumber()
    [SrezDesktop]::Click($preview.X + 621 * $scale, $preview.Y + 557 * $scale)
    Wait-Until 'MP4 export completes' { [SrezDesktop]::GetClipboardSequenceNumber() -ne $before } 35
    $mp4 = [Windows.Forms.Clipboard]::GetFileDropList()[0]
    if (!(Test-Path $mp4) -or [IO.Path]::GetExtension($mp4) -ne '.mp4') { throw 'Copy MP4 did not put a valid file in the clipboard.' }

    [SrezDesktop]::Click($preview.X + 204 * $scale, $preview.Y + 466 * $scale)
    $before = [SrezDesktop]::GetClipboardSequenceNumber()
    [SrezDesktop]::Click($preview.X + 621 * $scale, $preview.Y + 557 * $scale)
    Wait-Until 'GIF export completes' { [SrezDesktop]::GetClipboardSequenceNumber() -ne $before } 35
    $gif = [Windows.Forms.Clipboard]::GetFileDropList()[0]
    if (!(Test-Path $gif) -or [IO.Path]::GetExtension($gif) -ne '.gif') { throw 'Copy GIF did not put a valid file in the clipboard.' }
    Write-Host 'Video: dimmer, click-through, deliberate stop, trim, MP4 and GIF export passed.'

    Message (Get-Window 'preview') 16
    Wait-Until 'preview closes' { !(Visible 'preview') }
    $before = [SrezDesktop]::GetClipboardSequenceNumber()
    Start-Capture
    if (![SrezDesktop]::Key((Get-Window 'overlay'), 76)) { throw 'Cannot send capture shortcut' }
    Start-Sleep -Milliseconds 200
    Select-Area
    [SrezDesktop]::Click($left + 312, $bottom + 35)
    Wait-Until 'scrolling capture yields a clipboard image' {
        [SrezDesktop]::GetClipboardSequenceNumber() -ne $before
    } 25
    $long = Get-Image $before
    if ($long[0] -ne $shot[0] -or $long[1] -le $shot[1]) { throw 'Scrolling capture did not extend the image.' }
    Write-Host 'Automatic scrolling capture passed.'
} catch {
    if ($profileDir) {
        $cache = Join-Path $profileDir 'MediaCache'
        if (Test-Path $cache) {
            Get-ChildItem $cache -Recurse | Select-Object Name, Length | Out-String | Write-Host
            Get-ChildItem $cache -Filter '*.log' | ForEach-Object {
                Get-Content $_.FullName -Tail 10 | Write-Host
            }
        }
    }
    throw
} finally {
    if ($app -and !$app.HasExited) { Stop-Process -Id $app.Id -Force }
    $env:LOCALAPPDATA = $local
}

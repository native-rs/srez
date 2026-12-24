param(
    [Parameter(Mandatory)][ValidateSet('native','msi')][string]$Family,
    [Parameter(Mandatory)][string]$Candidate,
    [Parameter(Mandatory)][string]$Probe,
    [ValidateSet('clean','upgrade-current','upgrade-previous','upgrade-latest')][string]$Scenario='clean'
)
$ErrorActionPreference='Stop'
if($env:RUNNER_ENVIRONMENT -ne 'github-hosted'){throw 'Disposable Windows fixture only'}
$native=$Family -eq 'native'
$new=(Resolve-Path $Candidate).Path
$Probe=(Resolve-Path $Probe).Path
$dir=if($native){Join-Path $env:LOCALAPPDATA 'Programs/native/Srez Preview'}else{Join-Path $env:LOCALAPPDATA 'Srez binding fixture'}
$conf=Join-Path $env:LOCALAPPDATA 'Srez/settings.json'
$policy='HKCU:\Software\Policies\Microsoft\TabletPC'
$owner='HKCU:\Software\Srez\Snipping'
$start='HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$catalog=Join-Path $env:LOCALAPPDATA 'native/components'
$exe=Join-Path $dir 'Srez.exe'
if((Test-Path $dir) -or (Test-Path $conf)){throw 'Expected fresh test profile'}
foreach($id in 'hub','shell','clip','path'){if(Test-Path (Join-Path $catalog "native.$id.path")){throw "Not a standalone fixture: $id"}}
Add-Type -AssemblyName System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SrezShortcutCheck {
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string cls,string title);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [StructLayout(LayoutKind.Sequential)] struct Point {public int X,Y;}
    [StructLayout(LayoutKind.Sequential)] struct Rect {public int L,T,R,B;}
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h,out Rect r);
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr h,ref Point p);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x,int y);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags,uint dx,uint dy,uint data,UIntPtr ext);
    public static void Click(IntPtr h,int x,int y,int width,int height) {
        Rect r; if(!GetClientRect(h,out r)) throw new InvalidOperationException();
        var p=new Point{X=r.R*x/width,Y=r.B*y/height};
        if(!ClientToScreen(h,ref p)||!SetCursorPos(p.X,p.Y))throw new InvalidOperationException();
        mouse_event(2,0,0,0,UIntPtr.Zero);
        mouse_event(4,0,0,0,UIntPtr.Zero);
    }
}
'@

function Read-RegistryValue([string]$path,[string]$name) {
    $key=[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($path.Substring(6))
    if($null -eq $key){return $null}
    try {return $key.GetValue($name)} finally {$key.Close()}
}
function State {
    return [ordered]@{
        policy=(Read-RegistryValue $policy 'DisableSnippingTool')
        owner=(Read-RegistryValue $owner 'PolicyOwned')
        start=(Read-RegistryValue $start 'Srez')
    }
}
function Exec($path,$params) {
    $proc=Start-Process $path -ArgumentList $params -Wait -PassThru
    if($proc.ExitCode -notin 0,3010){throw "$path exited $($proc.ExitCode)"}
}
function Wait-Until([scriptblock]$test,[string]$why) {
    for($i=0;$i -lt 100;$i++){
        if(&$test){return}
        [Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 100
    }
    throw $why
}
function Key($seq) {
    [Windows.Forms.SendKeys]::SendWait($seq)
    Start-Sleep -Milliseconds 120
}


function Ack($Command,$Want,$Expected) {
    $reply=(& $Probe $Command $exe $Want | Out-String).Trim()
    if($LASTEXITCODE -ne 0 -or $reply -cne $Expected){throw "$Command $Want returned '$reply', expected '$Expected'"}
    Write-Host "PASS verified owner $Family $Command $Want -> $reply"
}
function Settings {
    if($app -and !$app.HasExited){Exec $exe '--settings'}else{
        $script:app=Start-Process $exe -ArgumentList '--settings' -PassThru
    }
    Wait-Until { $app.Refresh(); $app.MainWindowHandle -ne [IntPtr]::Zero -and ($app.MainWindowTitle -like '*Настройки*') } 'No real settings window'
    $script:window=$app.MainWindowHandle
    Wait-Until { [void][SrezShortcutCheck]::SetForegroundWindow($window); [SrezShortcutCheck]::GetForegroundWindow() -eq $window } 'Settings not in foreground'
}
function Choice {
    return (Get-Content $conf -Raw | ConvertFrom-Json).take_snipping_shortcut
}
function Ensure-Choice([bool]$value) {
    if((Choice) -eq $value){return}
    1..3 | ForEach-Object { Key '{TAB}' }
    Key '{ENTER}' # Windows tab
    Key '{TAB}'   # Autorun
    Key '{TAB}'   # Win+Shift+S
    Key ' '       # local consent only
    Wait-Until { (Choice) -eq $value } "Real settings did not save Win+Shift+S=$value"
}
function Quit-Srez {
    [SrezShortcutCheck]::Click($window,65,412,608,440)
    Wait-Until { $app.HasExited } 'Normal exit from Settings failed'
}
function Check-Fallback {
    Key '{ESC}'
    Wait-Until { ![SrezShortcutCheck]::IsWindowVisible($window) -and !$app.HasExited } 'Settings did not close normally'
    $form.Activate()
    [void][SrezShortcutCheck]::SetForegroundWindow($form.Handle)
    Wait-Until { [SrezShortcutCheck]::GetForegroundWindow() -eq $form.Handle } 'Could not focus synthetic target'
    Key '^+{F8}'
    $overlay=[SrezShortcutCheck]::FindWindow('SrezWindow','Срез · Захват')
    Wait-Until { $overlay -ne [IntPtr]::Zero -and [SrezShortcutCheck]::IsWindowVisible($overlay) } 'Independent Ctrl+Shift+F8 did not open the actual capture overlay'
    Write-Host "PASS $Family independent Ctrl+Shift+F8 opens real capture while Windows binding is not owned"
    [void][SrezShortcutCheck]::SetForegroundWindow($overlay)
    Key '{ESC}'
    Wait-Until { ![SrezShortcutCheck]::IsWindowVisible($overlay) } 'Esc did not leave capture overlay'
}
$form=[Windows.Forms.Form]::new()
$form.Text='Synthetic shortcut target'
$form.ShowInTaskbar=$false
$app=$null
function Install-Package([string]$Package) {
    if($native){Exec $Package '/silent'}else{
        Exec msiexec ("/i " + [char]34 + $Package + [char]34 + " /qn /norestart INSTALLFOLDER=" + [char]34 + $dir + [char]34 + " ADDLOCAL=Core SREZAUTORUN=0")
    }
    if(!(Test-Path $exe -PathType Leaf)){throw 'Installer did not place its executable'}
}
try {
    $upgrading=$Scenario -ne 'clean'
    if ($upgrading) {
        $asset=if ($native) {'Srez-Preview-Setup-0.1.26-x64.exe'} else {'Srez-0.1.26-x64.msi'}
        $hash=if ($native) {'0c13849d57fc374f4abb91d6716a009c241fb4003eea8e1f3bb312b12c4d5ace'} else {'ad61559dc32fdf8e8f1dacb16ba67829a645feb25090508135a0162af23d7028'}
        $from=if($Scenario -like 'upgrade-latest*'){'0.1.27'}elseif($Scenario -like 'upgrade-previous*'){'0.1.25'}else{'0.1.26'}
        if ($from -eq '0.1.25') {
            $asset=$asset.Replace('0.1.26','0.1.25')
            $hash=if ($native) {'22c6bd08f4126dc5ebfb48a1509062ca7e8a325c345c0640dd0ac59f24b4f672'} elseif ($Family -eq 'exe') {'803c8c181f8e02de2efaa926ab334f90fe090b473faddda530b160d49e3ce48a'} else {'38c6dc7be1f3d4de1e5e9de4185d1ba7a4c5a8ff4321fa25014fa9c765521fb4'}
        }
        if ($from -eq '0.1.27') {
            $asset=$asset.Replace('0.1.26','0.1.27')
            $hash=if ($native) {'23ea6a6d43a7af2a128aecda111149f4c2a29278e81ed5ce48638156e1e60abe'} elseif ($Family -eq 'exe') {'0d667cf5de80ab820f81f3c839abbbddca3bdf38c5c425ee61ec2cdc9c7a98b7'} else {'443b083ca4b6b3ce78c9612c4a86014c0de3aaa2539a3aaf9d034e4750a50745'}
        }
        $old=Join-Path $env:RUNNER_TEMP $asset
        Invoke-WebRequest "https://github.com/native-rs/srez/releases/download/v$from/$asset" -OutFile $old -TimeoutSec 90
        if ((Get-FileHash $old -Algorithm SHA256).Hash -ine $hash) {throw "Wrong public $from setup"}
        Install-Package $old
        if ((Get-Item $exe).VersionInfo.ProductVersion -ne $from) {throw "Expected an actual $from installation"}
        Settings
        Ensure-Choice $true
        Quit-Srez
        $oldConsent=(Get-FileHash $conf -Algorithm SHA256).Hash
    }
    Install-Package $new
    & "$PSScriptRoot/verify-binding-payload.ps1" -Family $Family -Package $new -Exe $exe -Scenario "binding-$Scenario"
    if ($upgrading -and (Get-FileHash $conf -Algorithm SHA256).Hash -ne $oldConsent) {throw 'Upgrade changed affirmative consent'}
    $before=State
    Ack 'persist' 'off' 'Deferred'
    $form.Show()
    [Windows.Forms.Application]::DoEvents()
    Settings
    if((Choice) -ne $upgrading){throw 'Clean or upgraded user consent differs'}
    Ack 'check' 'off' 'Applied(NotOwned)'
    if ($upgrading) {
        Ack 'persist' 'on' 'Applied(Owned)'
    } else {
        Ack 'persist' 'on' 'Applied(NotOwned)'
        if(Choice){throw 'Hub enable created local consent'}
        Ensure-Choice $true
        Ack 'check' 'on' 'Applied(Owned)'
    }
    $saved=(Get-FileHash $conf -Algorithm SHA256).Hash
    Ack 'persist' 'off' 'Applied(NotOwned)'
    Ack 'check' 'on' 'Conflict'
    if((Get-FileHash $conf -Algorithm SHA256).Hash -ne $saved){throw 'Hub overwrote the local preference'}
    Check-Fallback
    Settings
    Quit-Srez
    Ack 'check' 'off' 'Deferred'
    Settings
    if(!(Choice)){throw 'Cold startup lost saved consent'}
    Ack 'check' 'off' 'Applied(NotOwned)'
    Check-Fallback
    Settings
    Ack 'persist' 'on' 'Applied(Owned)'
    Ensure-Choice $false
    Ack 'check' 'on' 'Applied(NotOwned)'
    Check-Fallback
    $after=State
    if(($before | ConvertTo-Json -Compress) -cne ($after | ConvertTo-Json -Compress)){
        throw 'Bridge synchronization changed global Windows policy or autorun'
    }
    Settings
    Quit-Srez
    if($native){Exec "$dir/Uninstall.exe" '/silent'}else{Exec msiexec ("/x " + [char]34 + $new + [char]34 + " /qn /norestart")}
    if(Test-Path $exe){throw 'Installed executable survived uninstall'}
    Write-Host "PASS $Family installed live/closed/next cold boot Bridge coverage"
} finally {
    if($app -and !$app.HasExited){$app.Kill();$app.WaitForExit()}
    $form.Dispose()
}

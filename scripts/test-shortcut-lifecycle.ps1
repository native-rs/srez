param(
    [Parameter(Mandatory)][ValidateSet('native','msi','exe')][string]$Family,
    [Parameter(Mandatory)][ValidateSet('fresh','fresh-opt-in-wizard','upgrade-on','upgrade-off','upgrade-previous-on','upgrade-previous-off','upgrade-latest-on','upgrade-latest-off')][string]$Scenario,
    [Parameter(Mandatory)][string]$Candidate
)
$ErrorActionPreference='Stop'
if($env:RUNNER_ENVIRONMENT -ne 'github-hosted'){throw 'Disposable Windows fixture only'}
$native=$Family -eq 'native'
$wrapper=$Family -eq 'exe'
$upgrade=$Scenario.StartsWith('upgrade-')
$version=(Get-Content 'release-version' -Raw).Trim()
$new=(Resolve-Path $Candidate).Path
$dir=if($native){Join-Path $env:LOCALAPPDATA 'Programs/native/Srez Preview'}elseif($wrapper){Join-Path $env:LOCALAPPDATA 'Programs/Srez'}else{Join-Path $env:LOCALAPPDATA 'Srez shortcuts fixture'}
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
# MSI major upgrades legitimately remove the previous PE before replacing it.
# Read version in one operation; only an absent path is transient. Permission,
# malformed-file and other errors are not hidden by this readiness check.
function Read-WizardInstalledVersion([string]$Path) {
    try {
        $item=Get-Item -LiteralPath $Path -ErrorAction Stop
        if($item -isnot [IO.FileInfo]) {throw "Expected an executable file: $Path"}
        return $item.VersionInfo.ProductVersion
    } catch [System.Management.Automation.ItemNotFoundException] {
        return ''
    } catch [System.IO.FileNotFoundException] {
        return ''
    } catch [System.IO.DirectoryNotFoundException] {
        return ''
    }
}
# Deterministic readiness checks run in every ordinary EXE wizard lane.
if($wrapper) {
    $absent=Join-Path $env:RUNNER_TEMP ("srez-absent-"+[Guid]::NewGuid().ToString("N")+".exe")
    if((Read-WizardInstalledVersion $absent) -cne '') {throw 'Missing EXE was reported ready'}
    $nonFileRejected=$false
    try { $null=Read-WizardInstalledVersion ([IO.Path]::GetTempPath()) }
    catch {
        if($_.Exception.Message -notlike 'Expected an executable file:*'){throw}
        $nonFileRejected=$true
    }
    if(!$nonFileRejected){throw 'Version probe swallowed a non-file error'}
}
function Save-WizardFailure($Wizard,[string]$Version,[string]$Cause) {
    $out=(New-Item -ItemType Directory -Force wizard-failure).FullName
    try {
        $Wizard.Refresh()
        [ordered]@{
            expected_version=$Version; reason=$Cause; scenario=$Scenario;
            installer_pid=$Wizard.Id; installer_exited=$Wizard.HasExited;
            installer_caption=if(!$Wizard.HasExited){$Wizard.MainWindowTitle}else{''};
            foreground_window=[SrezShortcutCheck]::GetForegroundWindow().ToInt64();
            observed_version=(Read-WizardInstalledVersion $exe);
            msi_processes=@(Get-Process msiexec -ErrorAction SilentlyContinue | Select-Object Id,CPU,StartTime)
        } | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $out 'state.json') -Encoding utf8NoBOM
        foreach($job in @(Get-ChildItem -LiteralPath ([IO.Path]::GetTempPath()) -Filter "SrezSetup-$($Wizard.Id)-*" -Directory -ErrorAction SilentlyContinue)) {
            $log=Join-Path $job.FullName 'installation.log'
            if(Test-Path -LiteralPath $log -PathType Leaf){
                try { 
                    # Copy only this hosted wizard's actual Windows Installer log.
                    $i=[IO.File]::Open($log,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::ReadWrite)
                    try {
                        $o=[IO.File]::Create((Join-Path $out ($job.Name+'.log')))
                        try { $i.CopyTo($o) } finally { $o.Dispose() }
                    } finally { $i.Dispose() }
                } catch { Write-Warning "Could not read the wizard's active MSI log: $_" }
            }
        }
    } catch { Write-Warning "Could not collect complete installer diagnostics: $_" }
}
function Wait-InstalledFromWizard($Wizard,[string]$Version) {
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        $Wizard.Refresh()
        if ((Read-WizardInstalledVersion $exe) -ceq $Version) {
            Write-Host "Verified expected $Version executable after $($watch.ElapsedMilliseconds) ms in MSI wizard"
            return
        }
        if ($Wizard.HasExited) { throw "Graphical wizard exited ($($Wizard.ExitCode)) before exact $Version appeared" }
        [Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 100
    } while ($watch.ElapsedMilliseconds -lt 60000)
    throw "Graphical wizard did not place the requested $Version executable within 60 seconds"
}

function Key($seq) {
    [Windows.Forms.SendKeys]::SendWait($seq)
    Start-Sleep -Milliseconds 120
}

function Settings {
    $script:app=Start-Process $exe -ArgumentList '--settings' -PassThru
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
    Key ' '       # only dedicated routing control, no Windows policy command
    Wait-Until { (Choice) -eq $value } "Real settings did not save Win+Shift+S=$value"
}
function Quit-Srez {
    [SrezShortcutCheck]::Click($window,65,412,608,440)
    Wait-Until { $app.HasExited } 'Normal exit from Settings failed'
}
function Install-Actual($package,[string]$ver,[bool]$optIn=$false) {
    if($native){Exec $package '/silent'}
    elseif($wrapper){
        $wizard=Start-Process $package -PassThru
        try {
            Wait-Until { $wizard.Refresh(); $wizard.MainWindowHandle -ne [IntPtr]::Zero } 'GUI installer did not open'
            $dialog=$wizard.MainWindowHandle
            Wait-Until { [void][SrezShortcutCheck]::SetForegroundWindow($dialog);[SrezShortcutCheck]::GetForegroundWindow() -eq $dialog } 'GUI installer lost focus'
            if($optIn) {
                [SrezShortcutCheck]::Click($dialog,35,279,518,404)
                Start-Sleep -Milliseconds 150
            }
            [SrezShortcutCheck]::Click($dialog,422,363,518,404)
            Wait-InstalledFromWizard $wizard $ver
            if($optIn){
                # The MSI may finish before the GUI's completion callback records consent.
                Wait-Until { (Test-Path $conf) -and (Choice) -eq $true } 'Graphical wizard did not record explicit consent'
            }
            Wait-Until {
                $wizard.Refresh()
                if(!$wizard.HasExited){[void]$wizard.CloseMainWindow()}
                $wizard.HasExited
            } 'GUI installer did not reach a closable completion state'
        } catch {
            Save-WizardFailure $wizard $ver $_.Exception.Message
            throw
        } finally { if(!$wizard.HasExited){$wizard.Kill();$wizard.WaitForExit()} }
    }
    else{Exec msiexec ("/i " + [char]34 + $package + [char]34 + " /qn /norestart INSTALLFOLDER=" + [char]34 + $dir + [char]34 + " ADDLOCAL=Core SREZAUTORUN=0")}
    if((Get-Item $exe).VersionInfo.ProductVersion -ne $ver){throw 'Installer did not update existing product in place'}
}
function Check-Policy($before) {
    $after=State
    if($after.policy -cne $before.policy -or $after.owner -cne $before.owner -or [string]$after.start -cne [string]$before.start){
        throw "Srez changed a Windows policy: $($before | ConvertTo-Json -Compress) -> $($after | ConvertTo-Json -Compress)"
    }
}

$form=[Windows.Forms.Form]::new()
$form.Text='Synthetic shortcut target'
$form.ShowInTaskbar=$false
$app=$null
try {
    if($upgrade){
        $asset=if ($native) {'Srez-Preview-Setup-0.1.26-x64.exe'} elseif($wrapper) {'SrezSetup-0.1.26-x64.exe'} else {'Srez-0.1.26-x64.msi'}
        $hash=if ($native) {'0c13849d57fc374f4abb91d6716a009c241fb4003eea8e1f3bb312b12c4d5ace'} elseif($wrapper) {'154aa8644c3d8553513d3f27399a7fb72c97acc8a51dff8d14b8e70259746f45'} else {'ad61559dc32fdf8e8f1dacb16ba67829a645feb25090508135a0162af23d7028'}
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
        Invoke-WebRequest "https://github.com/native-rs/srez/releases/download/v$from/$asset" -OutFile $old
        if((Get-FileHash $old -Algorithm SHA256).Hash -ine $hash){throw 'Wrong public predecessor bytes'}
        Install-Actual $old $from
        Settings
        $expected=($Scenario.EndsWith('-on'))
        Ensure-Choice $expected
        Quit-Srez
        $configHash=(Get-FileHash $conf -Algorithm SHA256).Hash
    }else{
        $expected=($Scenario -eq 'fresh-opt-in-wizard')
    }
    $before=State
    if($before.policy -or $before.owner){throw 'Expected no baseline Snipping Tool policy'}
    if($upgrade -and $native -and $expected){
        $beforeExe=(Get-FileHash $exe -Algorithm SHA256).Hash
        $uninstaller=Join-Path $dir 'Uninstall.exe'
        $lock=[IO.File]::Open($uninstaller,'Open','Read','Read')
        try {
            $p=Start-Process $new -ArgumentList '/silent' -Wait -PassThru
            if($p.ExitCode -eq 0){throw 'Installer reported success with a locked owned uninstaller'}
        } finally {$lock.Dispose()}
        if((Get-FileHash $exe -Algorithm SHA256).Hash -ne $beforeExe -or (Get-FileHash $conf -Algorithm SHA256).Hash -ne $configHash){throw 'Rejected upgrade changed the old app or consent settings'}
        Check-Policy $before
        Write-Host 'PASS locked native .25 did not modify old app, consent or Windows policies'
    }
    Install-Actual $new $version ($Scenario -eq 'fresh-opt-in-wizard')
    & "$PSScriptRoot/verify-binding-payload.ps1" -Family $Family -Package $new -Exe $exe -Scenario "lifecycle-$Scenario"
    Check-Policy $before
    if($upgrade -and (Get-FileHash $conf -Algorithm SHA256).Hash -ne $configHash){throw 'Setup rewrote previous user preferences'}
    Settings
    if((Choice) -ne $expected){throw "Unexpected persisted shortcut state expected=$expected"}
    Check-Policy $before
    if(!$expected -and !$upgrade){
        Ensure-Choice $true
        Check-Policy $before
        # The next Ensure-Choice starts in Capture; restart the real app.
        Quit-Srez
        Settings
        if(!(Choice)){throw 'New explicit choice did not survive a fresh launch'}
    }
    Ensure-Choice $false
    Check-Policy $before
    Key '{ESC}'
    Wait-Until { ![SrezShortcutCheck]::IsWindowVisible($window) -and !$app.HasExited } 'Esc did not leave capture agent running'
    $form.Show()
    $form.Activate()
    [void][SrezShortcutCheck]::SetForegroundWindow($form.Handle)
    Wait-Until { [SrezShortcutCheck]::GetForegroundWindow() -eq $form.Handle } 'Could not focus synthetic target'
    Key '^+{F8}'
    $overlay=[SrezShortcutCheck]::FindWindow('SrezWindow','Срез · Захват')
    Wait-Until { $overlay -ne [IntPtr]::Zero -and [SrezShortcutCheck]::IsWindowVisible($overlay) } 'Fallback key did not open the real capture overlay'
    Write-Host "PASS Srez $Family $Scenario $version default/retained=$expected; no policy writes; native alternative capture opens"
} finally {
    if($app -and !$app.HasExited){$app.Kill();$app.WaitForExit()}
    $form.Dispose()
}

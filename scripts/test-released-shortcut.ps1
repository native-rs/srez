param([Parameter(Mandatory)][ValidateSet('native','msi')][string]$Family)
$ErrorActionPreference='Stop'
if($env:RUNNER_ENVIRONMENT -ne 'github-hosted'){throw 'Disposable Windows fixture only'}
$native=$Family -eq 'native'
$asset=if ($native) {'Srez-Preview-Setup-0.1.22-x64.exe'} else {'Srez-0.1.22-x64.msi'}
$hash=if ($native) {'e2e514280cc15bec0624c0175e13e46677a50ec9a79b1921a0679d9b90a0f532'} else {'63ac45e05e182b2b3d746bd507b0cd66342798ba94a95600297ecafe34bfa0bb'}
$file=Join-Path $env:RUNNER_TEMP $asset
Invoke-WebRequest "https://github.com/native-rs/srez/releases/download/v0.1.22/$asset" -OutFile $file
if((Get-FileHash $file -Algorithm SHA256).Hash -ine $hash){throw 'Wrong public installer'}
Add-Type -AssemblyName System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SrezShortcutCheck {
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string cls,string title);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
}
'@
$dir=if($native){Join-Path $env:LOCALAPPDATA 'Programs/native/Srez Preview'}else{Join-Path $env:LOCALAPPDATA 'Srez shortcuts fixture'}
$conf=Join-Path $env:LOCALAPPDATA 'Srez/settings.json'
$policy='HKCU:\Software\Policies\Microsoft\TabletPC'
$owner='HKCU:\Software\Srez\Snipping'
$start='HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$catalog=Join-Path $env:LOCALAPPDATA 'native/components'
$exe=Join-Path $dir 'Srez.exe'
if((Test-Path $dir) -or (Test-Path $conf)){throw 'Expected fresh test profile'}
foreach($id in 'hub','shell','clip','path'){if(Test-Path (Join-Path $catalog "native.$id.path")){throw "Not a standalone fixture: $id"}}
function State {
    return [ordered]@{
        policy=(Get-ItemPropertyValue $policy 'DisableSnippingTool' -ErrorAction SilentlyContinue)
        owner=(Get-ItemPropertyValue $owner 'PolicyOwned' -ErrorAction SilentlyContinue)
        start=(Get-ItemPropertyValue $start 'Srez' -ErrorAction SilentlyContinue)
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
$before=State
$form=[Windows.Forms.Form]::new()
$form.Text='Synthetic shortcut target'
$form.ShowInTaskbar=$false
$app=$null
try {
    if($native){Exec $file '/silent'}else{Exec msiexec ("/i " + [char]34 + $file + [char]34 + " /qn /norestart INSTALLFOLDER=" + [char]34 + $dir + [char]34 + " ADDLOCAL=Core SREZAUTORUN=0")}
    $installedState=State
    if($installedState.policy -ne $before.policy -or $installedState.owner -ne $before.owner -or $installedState.start){throw 'Fresh no-autorun install set a policy or a nonempty startup command'}
    $form.Show()
    [Windows.Forms.Application]::DoEvents()
    $app=Start-Process $exe -ArgumentList '--settings' -PassThru
    Wait-Until { $app.Refresh(); $app.MainWindowHandle -ne [IntPtr]::Zero -and ($app.MainWindowTitle -like '*Настройки*') } 'No real settings window'
    $window=$app.MainWindowHandle
    Wait-Until { [void][SrezShortcutCheck]::SetForegroundWindow($window); [SrezShortcutCheck]::GetForegroundWindow() -eq $window } 'Settings not in foreground'
    if ((Get-Content $conf -Raw | ConvertFrom-Json).take_snipping_shortcut -ne $true) {throw 'Expected public default Win+Shift+S preference on'}
    1..3 | ForEach-Object { Key '{TAB}' }
    Key '{ENTER}' # Windows tab
    Key '{TAB}'   # Autorun
    Key '{TAB}'   # Win+Shift+S
    Key ' '       # opt-out; do not touch the separate policy
    Wait-Until { (Get-Content $conf -Raw | ConvertFrom-Json).take_snipping_shortcut -eq $false } 'Real settings did not turn off capture routing'
    if(((State) | ConvertTo-Json -Compress) -cne ($installedState | ConvertTo-Json -Compress)){throw 'System policy or autorun changed when releasing the chord'}
    Key '{ESC}'
    Wait-Until { ![SrezShortcutCheck]::IsWindowVisible($window) -and !$app.HasExited } 'Settings did not close or app exited'
    $form.Activate()
    [void][SrezShortcutCheck]::SetForegroundWindow($form.Handle)
    Wait-Until { [SrezShortcutCheck]::GetForegroundWindow() -eq $form.Handle } 'Could not focus synthetic target'
    Key '^+{F8}'
    $overlay=[SrezShortcutCheck]::FindWindow('SrezWindow','Срез · Захват')
    Wait-Until { $overlay -ne [IntPtr]::Zero -and [SrezShortcutCheck]::IsWindowVisible($overlay) } 'Fallback hotkey did not open the real capture overlay'
    Write-Host "PASS released $Family v0.1.22: default opt-in, real UI switch off, Ctrl+Shift+F8 standalone, no policy or autorun changes"
} finally {
    if($app -and !$app.HasExited){$app.Kill();$app.WaitForExit()}
    $form.Dispose()
}
if($native){Exec "$dir/Uninstall.exe" '/silent'}else{Exec msiexec ("/x " + [char]34 + $file + [char]34 + " /qn /norestart")}
if(((State) | ConvertTo-Json -Compress) -cne ($before | ConvertTo-Json -Compress) -or (Test-Path $exe)){throw 'Uninstall changed policy or left the executable'}

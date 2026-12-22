param([Parameter(Mandatory)][ValidateSet('native','msi')] [string]$Family,
      [Parameter(Mandatory)][string]$Installer)
$ErrorActionPreference='Stop'
$native=$Family -eq 'native'
$Installer=(Resolve-Path $Installer).Path
$dir=if($native){Join-Path $env:LOCALAPPDATA 'Programs/native/Srez Preview'}else{Join-Path $env:LOCALAPPDATA 'Srez lifecycle fixture'}
$app=Join-Path $dir 'Srez.exe'
$marker=Join-Path $env:LOCALAPPDATA 'native/components/native.srez.path'
$off=[IO.Path]::ChangeExtension($marker,'.off')
function Exec($exe,$a,[int[]]$expected=@(0,3010)){
    $p=Start-Process $exe -ArgumentList $a -Wait -PassThru
    if($p.ExitCode -notin $expected){throw "$exe exited $($p.ExitCode)"}
}
function Install($package){
    if($native){Exec $package '/silent'}else{Exec msiexec "/i `"$package`" /qn /norestart INSTALLFOLDER=`"$dir`" ADDLOCAL=Core SREZAUTORUN=0"}
}
function Uninstall($package){
    if($native){Exec "$dir/Uninstall.exe" '/silent'}else{Exec msiexec "/x `"$package`" /qn /norestart"}
}
function CheckRegistration(){
    # Use the normal settings entry point. The packaged app registers itself on first launch.
    $p=Start-Process $app -ArgumentList '--settings' -PassThru
    try {
        for($i=0;$i -lt 100 -and !(Test-Path $marker);$i++){Start-Sleep -Milliseconds 100}
        if(!(Test-Path $marker) -or [IO.Path]::GetFullPath([IO.File]::ReadAllText($marker)) -ine [IO.Path]::GetFullPath($app)){throw 'Missing/mismatched owner after startup'}
    } finally {if(!$p.HasExited){Stop-Process -Id $p.Id;$null=$p.WaitForExit(5000)}}
}
$settings=Join-Path $env:LOCALAPPDATA 'Srez/settings.json'
if((Test-Path $marker) -or (Test-Path $settings)){throw 'Expected isolated user profile'}
foreach($mode in @('owner','foreign','missing')){
    Install $Installer
    CheckRegistration
    [IO.Directory]::CreateDirectory((Split-Path $settings)) | Out-Null
    [IO.File]::WriteAllText($settings,('{"frames_per_second":30,"qa_case":"'+$mode+'"}'))
    $settingsHash=(Get-FileHash $settings).Hash
    [IO.File]::WriteAllText($off,'disabled')
    $foreign=Join-Path $env:LOCALAPPDATA 'Other Srez/Srez.exe'
    if($mode -eq 'foreign'){[IO.File]::WriteAllText($marker,$foreign)}
    if($mode -eq 'missing'){[IO.File]::Delete($marker)}
    Uninstall $Installer
    if(Test-Path $app){throw 'Executable not removed'}
    if(!(Test-Path $settings) -or (Get-FileHash $settings).Hash -cne $settingsHash){throw 'User settings changed on uninstall'}
    if([IO.File]::ReadAllText($off) -cne 'disabled'){throw 'Disable preference lost'}
    if($mode -eq 'foreign'){
        if([IO.File]::ReadAllText($marker) -cne $foreign){throw 'Foreign owner touched'}
        [IO.File]::Delete($marker) # fixture only, restore next fresh case
    } elseif(Test-Path $marker){throw 'Removed executable still registered'}
    for($i=0;$i -lt 120 -and (Test-Path "$dir/Uninstall.exe");$i++){Start-Sleep -Milliseconds 100}
    if(Test-Path "$dir/Uninstall.exe"){throw 'Owned uninstaller did not exit'}
    Write-Host "PASS $Family $mode (off unchanged)"
}
if(!$native){
    # Disposable instrumented copy only. Type 19 fails just before InstallFinalize,
    # after RemoveFiles; the marker must survive rollback, then disappear on success.
    $copy=Join-Path $env:RUNNER_TEMP 'srez-injected-rollback.msi'
    Copy-Item $Installer $copy
    $wi=New-Object -ComObject WindowsInstaller.Installer
    $db=$wi.OpenDatabase($copy,1)
    foreach($sql in @(
        "INSERT INTO ``CustomAction`` (``Action``, ``Type``, ``Target``) VALUES ('QaStopRemoval', 19, 'QA rollback fixture')",
        "INSERT INTO ``InstallExecuteSequence`` (``Action``, ``Condition``, ``Sequence``) VALUES ('QaStopRemoval', 'REMOVE=`"ALL`" AND SREZ_QA_FAIL_UNINSTALL', 6599)"
    )){$v=$db.OpenView($sql);[void]$v.Execute();[void]$v.Close();[void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($v)}
    $null=$db.Commit()
    [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($db)
    [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($wi)
    Install $copy
    CheckRegistration
    $prior=[IO.File]::ReadAllText($marker)
    Exec msiexec "/x `"$copy`" /qn /norestart SREZ_QA_FAIL_UNINSTALL=1" @(1603)
    if(!(Test-Path $app) -or [IO.File]::ReadAllText($marker) -cne $prior){throw 'Failed uninstall lost app or prior marker'}
    Uninstall $copy
    if((Test-Path $app) -or (Test-Path $marker)){throw 'Retry after rollback failed'}
    Write-Host 'PASS MSI late failure rollback and successful retry'
}

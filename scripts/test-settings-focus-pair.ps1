param([Parameter(Mandatory)][string]$Candidate,[Parameter(Mandatory)][string]$Output,
      [ValidateSet('light','dark')][string]$Scheme)
$ErrorActionPreference='Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'Disposable runner only' }
Add-Type -AssemblyName System.Drawing
$null=New-Item $Output -ItemType Directory -Force
$baseline=Join-Path $env:RUNNER_TEMP 'focus-baseline-0.1.25.exe'
Invoke-WebRequest 'https://github.com/native-rs/srez/releases/download/v0.1.25/Srez-Preview-Setup-0.1.25-x64.exe' -OutFile $baseline
if ((Get-FileHash $baseline).Hash -ne '22c6bd08f4126dc5ebfb48a1509062ca7e8a325c345c0640dd0ac59f24b4f672') {throw 'Wrong v0.1.25 public setup'}
$dir=Join-Path $env:LOCALAPPDATA 'Programs\native\Srez Preview'
$exe=Join-Path $dir 'Srez.exe'
if (Test-Path $dir) {throw 'Expected fresh test account'}
$themePath='Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
$valueName='AppsUseLightTheme'
$hkcu=[Microsoft.Win32.Registry]::CurrentUser
$readOptions=[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames
$key=$hkcu.OpenSubKey($themePath,$true)
$hadKey=$null -ne $key
$hadValue=$hadKey -and ($key.GetValueNames() -contains $valueName)
if ($hadValue) {
  $oldKind=$key.GetValueKind($valueName)
  $oldData=$key.GetValue($valueName,$null,$readOptions)
}

function Setup([string]$path) {
  $p=Start-Process $path -ArgumentList '/silent' -PassThru
  try { $null=$p.Handle; if (!$p.WaitForExit(90000) -or $p.ExitCode -ne 0) {throw "Setup failed: $path ($($p.ExitCode))"} } finally {$p.Dispose()}
}
# Measure two full, uninterrupted scanlines across the middle of the chosen button's
# top edge, excluding text, semitransparent corners, borders and the mouse pointer.
function Get-FocusRows([string]$file,$geometry,[int]$left,[int]$expected) {
  $bmp=[Drawing.Bitmap]::new($file)
  try {
    $scaleX=$geometry.width/608.0; $scaleY=$geometry.height/440.0
    $x1=[int]($geometry.clientX+($left+13)*$scaleX)
    $x2=[int]($geometry.clientX+($left+63)*$scaleX)
    $top=[int]($geometry.clientY+172*$scaleY)
    $rows=for ($y=$top; $y -lt $top+[int][Math]::Ceiling(5*$scaleY); $y++) {
      $n=0; for($x=$x1;$x -lt $x2;$x++){$c=$bmp.GetPixel($x,$y); if ($c.R -eq $expected -and $c.G -eq $expected -and $c.B -eq $expected){$n++}}
      if($n -eq $x2-$x1){$y-$top}
    }
    return $rows
  } finally {$bmp.Dispose()}
}
$report=[ordered]@{}; $n=if($Scheme -eq 'light'){61}else{200}
try {
  $val=if($Scheme -eq 'light'){1}else{0}
  if (!$hadKey) {$key=$hkcu.CreateSubKey($themePath)}
  $key.SetValue($valueName,$val,[Microsoft.Win32.RegistryValueKind]::DWord)
  if ($key.GetValue($valueName) -ne $val) {throw 'Failed to select requested app theme'}
  foreach ($kind in 'baseline','candidate') {
    $setup=if($kind -eq 'baseline'){$baseline}else{$Candidate}
    Setup $setup
    $sub=Join-Path $Output $kind
    powershell.exe -STA -NoProfile -File scripts/test-settings-keyboard.ps1 -Binary $exe -Output $sub -CompareFocus
    if($LASTEXITCODE){throw "Settings keyboard test failed for $kind"}
    $geom=Get-Content (Join-Path $sub 'geometry.json') -Raw | ConvertFrom-Json
    $f30=@(Get-FocusRows (Join-Path $sub 'srez-settings-video-focus-30-raw.png') $geom 422 $n)
    $f60=@(Get-FocusRows (Join-Path $sub 'srez-settings-video-focus-60-raw.png') $geom 504 $n)
    $clicked=@(Get-FocusRows (Join-Path $sub 'srez-settings-video-pointer-30-raw.png') $geom 422 $n)
    $report[$kind]=[ordered]@{geometry=$geom;scheme=$Scheme;setupSha=(Get-FileHash $setup).Hash;focused30=$f30;focused60=$f60;pointer30=$clicked}
    $report | ConvertTo-Json -Depth 6 | Set-Content (Join-Path $Output 'compare.json')
    # A fractional DPI may put one edge on a partial row. The rounded stroke must
    # still cover at least floor(2*scale) consecutive, exact-colour rows at 96 DPI.
    if($kind -eq 'candidate') {
      $b=$report['baseline'].geometry
      if ($b.dpi -ne $geom.dpi -or $b.width -ne $geom.width -or $b.height -ne $geom.height -or $b.installedSha -eq $geom.installedSha) {throw 'Not a comparable pair of distinct installed binaries'}
      $required=if ($geom.dpi -eq 96){2}else{[Math]::Max(1,[Math]::Floor(2*$geom.height/440)-1)}
      foreach($arr in @(@{r=$f30},@{r=$f60})) {
        $rows=@($arr.r); if($rows.Count -lt $required){throw "$kind $Scheme misses the solid native./design cue"}
        if($required -ge 2 -and ($rows[1]-$rows[0] -ne 1)){throw 'Non-contiguous focus stroke'}
      }
    } elseif($f30.Count -gt 0 -or $f60.Count -gt 0) {throw 'Control release unexpectedly has the new focus cue'}
    if ($clicked.Count -gt 0) {throw 'Pointer activation retained keyboard cue'}
    $uninstaller=Join-Path $dir 'Uninstall.exe'
    Setup $uninstaller
    # native-setup retires its own in-use uninstaller after the child exits.
    $wait=[Diagnostics.Stopwatch]::StartNew()
    while ((Test-Path -LiteralPath $uninstaller) -and $wait.ElapsedMilliseconds -lt 15000) {Start-Sleep -Milliseconds 100}
    if((Test-Path -LiteralPath $uninstaller) -or (Test-Path -LiteralPath $exe)){throw 'App removal did not finish'}
  }
} finally {
  if ($null -ne $key) {
    try {
      if ($hadValue) {$key.SetValue($valueName,$oldData,$oldKind)}
      else {$key.DeleteValue($valueName,$false)}
      $removeCreatedKey=(!$hadKey -and $key.ValueCount -eq 0 -and $key.SubKeyCount -eq 0)
    } finally {$key.Dispose()}
    if ($removeCreatedKey) {$hkcu.DeleteSubKey($themePath,$false)}
  }
}

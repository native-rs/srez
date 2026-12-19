param(
    [Parameter(Mandatory)][ValidateSet('native','msi','exe')][string]$Family,
    [Parameter(Mandatory)][string]$Package,
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$Scenario
)
$ErrorActionPreference='Stop'
if($env:RUNNER_ENVIRONMENT -ne 'github-hosted'){throw 'Disposable Windows fixture only'}
$build=Get-Content 'binding-build/srez-build.json' -Raw | ConvertFrom-Json
$v=(Get-Content release-version -Raw).Trim()
if ($build.source_commit -cne $env:GITHUB_SHA -or $build.tag -cne "v$v" -or $build.component -cne 'native.srez') {throw 'Unexpected build provenance'}
$record=$build.packages.$Family
$asset=if ($Family -eq 'native') {
    $meta=Get-Content 'binding-native/nativesetup-identity.json' -Raw | ConvertFrom-Json
    if ($meta.source_commit -cne $build.source_commit -or $meta.tag -cne $build.tag) {throw 'Native setup archive differs from exact candidate'}
    $meta
} else { $record }
$pkg=Get-Item -LiteralPath $Package
$pe=Get-Item -LiteralPath $Exe
if($pkg.Name -cne $asset.asset_name -or $pkg.Length -ne $asset.asset_bytes -or
   (Get-FileHash $pkg.FullName -Algorithm SHA256).Hash -ine $asset.asset_sha256) {
    throw 'Candidate did not install from the original packaged setup'
}
if($pe.Name -cne $record.installed_exe -or $pe.Length -ne $record.installed_exe_bytes -or
   (Get-FileHash $pe.FullName -Algorithm SHA256).Hash -ine $record.installed_exe_sha256 -or $pe.VersionInfo.ProductVersion -cne $v) {
    throw 'Installed PE differs from the original packaged executable'
}
$arpBase='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
if ($Family -eq 'native') {
    $arp=Get-ItemProperty (Join-Path $arpBase 'native.Srez.Preview_is1')
    $kind='native-setup'
} else {
    $registered=@(Get-ChildItem -LiteralPath $arpBase | Get-ItemProperty | Where-Object {
        $_.DisplayName -ceq 'Srez' -and $_.DisplayVersion -ceq $v -and $_.InstallLocation -and
        [IO.Path]::GetFullPath($_.InstallLocation).TrimEnd('\') -ieq $pe.Directory.FullName
    })
    if ($registered.Count -ne 1) {throw 'Installed MSI identity is not unique'}
    $arp=$registered[0]
    $kind=if ($Family -eq 'msi') {'msi'} else {'msi-wrapper'}
}
if (!$arp.UninstallString -or $arp.DisplayVersion -cne $v) {throw 'Expected normal app removal registration'}
$proof=[ordered]@{
  schema='native.binding-evidence.v1'; repository_id=[long]$env:GITHUB_REPOSITORY_ID; component='native.srez';
  tag=$build.tag; source_commit=$build.source_commit; sdk_rev=$build.sdk_rev; bridge_rev=$build.bridge_rev;
  scenario=$Scenario; platform='windows-x64'; packages=@(
    [ordered]@{family=$kind; asset_name=$pkg.Name; asset_bytes=$pkg.Length; asset_sha256=$asset.asset_sha256;
      installed_exe=$pe.Name; installed_exe_bytes=$pe.Length; installed_exe_sha256=$record.installed_exe_sha256;
      arp_identity=$arp.PSChildName; windows_run_id=[long]$env:GITHUB_RUN_ID}
  )
}
$out=(New-Item -ItemType Directory -Force binding-evidence).FullName
$proof | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $out "native.srez-$Family-$Scenario.json") -Encoding utf8NoBOM
Write-Host "Verified exact $kind package + $($pe.Name) digest $($record.installed_exe_sha256), ARP $($arp.PSChildName)"

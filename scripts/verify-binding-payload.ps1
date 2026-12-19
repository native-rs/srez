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
    if (!$arp.UninstallString -or $arp.DisplayVersion -cne $v) {throw 'Expected normal app removal registration'}
    $identity=$arp.PSChildName
    $kind='native-setup'
} else {
    # The per-user MSI is registered with Windows Installer, not necessarily
    # a visible HKCU\...\Uninstall value. Verify exact ProductCode from the
    # very MSI embedded in the graphical wrapper.
    Add-Type -TypeDefinition @'
using System.Runtime.InteropServices;
using System.Text;
public static class SrezInstallerProductQa {
    [DllImport("msi.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
    public static extern int MsiQueryProductStateW(string product);
    [DllImport("msi.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
    static extern uint MsiGetProductInfoW(string product, string property, StringBuilder value, ref uint capacity);
    public static string Property(string product, string property) {
        uint capacity=32768;
        var value=new StringBuilder((int)capacity);
        uint rc=MsiGetProductInfoW(product,property,value,ref capacity);
        if(rc!=0) throw new System.ComponentModel.Win32Exception((int)rc);
        return value.ToString();
    }
}
'@
    $identity=$build.msi_product_code
    if ($identity -notmatch '^\{[0-9A-Fa-f]{8}(-[0-9A-Fa-f]{4}){3}-[0-9A-Fa-f]{12}\}$' -or
        [SrezInstallerProductQa]::MsiQueryProductStateW($identity) -ne 5 -or
        [SrezInstallerProductQa]::Property($identity,'VersionString') -cne $v -or
        [IO.Path]::GetFullPath([SrezInstallerProductQa]::Property($identity,'InstallLocation')).TrimEnd('\') -ine $pe.Directory.FullName) {
        throw 'Exact installed MSI identity and folder not registered'
    }
    $kind=if ($Family -eq 'msi') {'msi'} else {'msi-wrapper'}
}
$proof=[ordered]@{
  schema='native.binding-evidence.v1'; repository_id=[long]$env:GITHUB_REPOSITORY_ID; component='native.srez';
  tag=$build.tag; source_commit=$build.source_commit; sdk_rev=$build.sdk_rev; bridge_rev=$build.bridge_rev;
  scenario=$Scenario; platform='windows-x64'; packages=@(
    [ordered]@{family=$kind; asset_name=$pkg.Name; asset_bytes=$pkg.Length; asset_sha256=$asset.asset_sha256;
      installed_exe=$pe.Name; installed_exe_bytes=$pe.Length; installed_exe_sha256=$record.installed_exe_sha256;
      arp_identity=$identity; windows_run_id=[long]$env:GITHUB_RUN_ID}
  )
}
$out=(New-Item -ItemType Directory -Force binding-evidence).FullName
$proof | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $out "native.srez-$Family-$Scenario.json") -Encoding utf8NoBOM
Write-Host "Verified exact $kind package + $($pe.Name) digest $($record.installed_exe_sha256), installation identity $identity"

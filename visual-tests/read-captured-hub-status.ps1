
param([Parameter(Mandatory)][string]$Dir)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Drawing
$phase=@(Get-ChildItem -LiteralPath $Dir -Filter '*-status.png' | Sort-Object Name)
if (!$phase.Count) { throw 'No exact installed app snapshots were created' }
foreach ($f in $phase) {
    $bitmap=[Drawing.Bitmap]::new($f.FullName)
    $region=[Drawing.Rectangle]::new(0, $bitmap.Height - 55, 1024, 55)
    $c=$bitmap.Clone($region,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $buf=[IO.MemoryStream]::new()
    try {
        $c.Save($buf,[Drawing.Imaging.ImageFormat]::Png)
        $data=[Convert]::ToBase64String($buf.ToArray())
        for($i=0;$i -lt $data.Length;$i+=1000) {
            $len=[Math]::Min(1000,$data.Length-$i)
            Write-Output ("PNG_CROP " + $f.Name + " " + $i + " " + $data.Substring($i,$len))
        }
    } finally { $buf.Dispose(); $c.Dispose(); $bitmap.Dispose() }
}

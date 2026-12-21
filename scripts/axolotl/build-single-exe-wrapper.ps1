param(
  [Parameter(Mandatory=$true)][string]$PortableZip,
  [Parameter(Mandatory=$true)][string]$Output
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$target = Join-Path $root 'target/wrapper'
$manifest = Join-Path $root 'tools/single-exe-wrapper/Cargo.toml'
$resource = Get-ChildItem "$root/target/release/build/ymcl_gui-*/out/resource.lib" | Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (!$resource) { throw 'Build the desktop release before packaging' }
$payload = Get-Item -LiteralPath $PortableZip
$outputPath = [IO.Path]::GetFullPath($Output)
if ($payload.FullName -eq $outputPath) {throw 'Output must differ from input'}
$env:YMCL_ZIP_SHA256 = (Get-FileHash -LiteralPath $payload.FullName -Algorithm SHA256).Hash
$env:YMCL_ZIP_LEN = $payload.Length.ToString()
cargo rustc --manifest-path $manifest --release --locked --target-dir $target -- -C "link-arg=$($resource.FullName)"
if ($LASTEXITCODE) { throw 'Portable wrapper compilation failed' }
$stub = Join-Path $target 'release/ymcl-portable.exe'
[IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($outputPath)) | Out-Null
$temp = "$outputPath.$([Guid]::NewGuid()).tmp"
$out = [IO.File]::Open($temp,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write)
try {
    foreach ($file in @($stub,$payload.FullName)) {
        $stream = [IO.File]::OpenRead($file)
        try { $stream.CopyTo($out) } finally { $stream.Dispose() }
    }
} finally { $out.Dispose() }
if ([IO.File]::Exists($outputPath)) {
    [IO.File]::Replace($temp,$outputPath,$null)
} else {
    [IO.File]::Move($temp,$outputPath)
}
Get-FileHash -LiteralPath $outputPath -Algorithm SHA256

# Windows CI, run after cargo build --release --locked -p larp --target x86_64-pc-windows-msvc.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Repository,
    [Parameter(Mandatory)][string]$Output,
    [Parameter(Mandatory)][string]$ShaderArchive,
    [Parameter(Mandatory)][string]$DxrArchive,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{12}-[0-9]{14}$')][string]$BuildId,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$Commit
)
$ErrorActionPreference = 'Stop'
$root = (Get-Item -LiteralPath $Repository).FullName
$exe = Join-Path $root 'target/x86_64-pc-windows-msvc/release/vodka.exe'
$shaderList = Join-Path $root 'scripts/shader-pack.sha256'
$runtimeSpec = Join-Path $root 'scripts/get-runtimes.ps1'
$allowed = '^[0-9a-f]{16}\.(compute|pixel|vertex|mesh)\.(dxil|views|interface|cbvs|srvs|tsrvs|tuavs)$'
$utf = [Text.UTF8Encoding]::new($false)
function Assert-CiInput([string]$Path) {
    $file = Get-Item -LiteralPath $Path
    if ($file.PSIsContainer -or !$file.Length) { throw "Missing or empty file $Path" }
    for ($p = $file.FullName; $p -ne $root; $p = [IO.Path]::GetDirectoryName($p)) {
        if (!$p -or !$p.StartsWith($root + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase) -or
            [IO.File]::GetAttributes($p).HasFlag([IO.FileAttributes]::ReparsePoint)) { throw "Unexpected input path $Path" }
    }
}
Assert-CiInput $exe
# Same embedded identifier as the upstream release script. Never run the executable.
function Assert-PortableBuildId([byte[]]$Bytes, [string]$Commit, [string]$BuildId) {
    $text = [Text.Encoding]::Latin1.GetString($Bytes)
    $ids = @([regex]::Matches($text, 'VODKA-BUILD-ID:([0-9a-f]{12}-[0-9]{14});') |
        ForEach-Object { $_.Groups[1].Value } | Select-Object -Unique)
    if (!$BuildId.StartsWith($Commit.Substring(0,12) + '-', [StringComparison]::Ordinal) -or
        $ids.Count -ne 1 -or $ids[0] -cne $BuildId) {
        throw 'Runner build ID does not match the requested commit and build'
    }
}
Assert-PortableBuildId ([IO.File]::ReadAllBytes($exe)) $Commit $BuildId
Assert-CiInput $runtimeSpec
Assert-CiInput (Join-Path $root 'LICENSE')
if (Test-Path -LiteralPath $Output) { throw "Use a fresh output directory" }

# Read the runner's pinned versions as text. Never execute the runtime downloader in CI.
$raw = [IO.File]::ReadAllText($runtimeSpec)
function Get-Pin([string]$Text, [string]$Key) {
    [regex]::Match($Text, "(?m)^\s*$Key = '([^']+)'").Groups[1].Value
}
$groups = foreach ($component in 'D3D12','FSR','DLSS','Streamline') {
    $block = [regex]::Match($raw,"(?ms)^    $component = @\{(.+?)^    \}").Groups[1].Value
    $folder = Get-Pin $block 'Folder'
    $url = Get-Pin $block 'Archive'
    $archive = Get-Pin $block 'ArchiveSha256'
    if (!$url) { $url = Get-Pin $raw ('\$' + $component.ToLowerInvariant()) }
    $files = @([regex]::Matches($block,"New-RuntimeFile '([^']+)' '([0-9A-Fa-f]{64})'(?: '([^']+)')?") | ForEach-Object {
        $name = $_.Groups[1].Value
        $member = if ($_.Groups[3].Success) { $_.Groups[3].Value } else { $name }
        if ($name -notmatch '^[a-z0-9_.-]+\.(dll|md|txt)$' -or $member -notmatch '^[a-z0-9_.+/-]+$' -or
            $member.StartsWith('/') -or ($member -split '/') -contains '..') { throw "Invalid runtime path in $component" }
        [ordered]@{Name=$name; Member=$member; Sha=$_.Groups[2].Value.ToUpperInvariant()}
    })
    if ($folder -ne $component -or $url -notmatch '^https://(github\.com|api\.nuget\.org)/' -or
        $files.Count -eq 0 -or $files.Count -ne [regex]::Matches($block, 'New-RuntimeFile\b').Count -or
        ($component -in 'D3D12','Streamline' -and $archive -notmatch '^[a-f0-9]{64}$') -or
        ($component -in 'FSR','DLSS' -and $url -notmatch '/raw/[a-f0-9]{40}(/|$)')) {
        throw "Unrecognized runtime pin format for $component"
    }
    [ordered]@{Folder=$folder;Url=$url;Archive=$archive.ToUpperInvariant();Files=$files}
}

# This fork tracks the replacement pack by hash, not as build output.
Assert-CiInput $shaderList
if ((Get-FileHash -LiteralPath $ShaderArchive -Algorithm SHA256).Hash -ne 'C8AD9FE90938B6AD6D34B4731242C82A784F9336A2F5AEF1C100BB2020B69EC4') {
    throw 'Unexpected VODKA v0.6.1 archive SHA-256'
}
$members = @{}
foreach ($line in Get-Content -LiteralPath $shaderList) {
    if (!$line.Trim()) { continue }
    $sha,$name = $line.Trim() -split '\s+',2
    if ($sha -notmatch '^[a-f0-9]{64}$' -or $name -notmatch $allowed -or $members.ContainsKey($name)) {
        throw 'Invalid or duplicate shader pin'
    }
    $members.Add($name,$sha)
}
if (!($members.Keys -match '\.dxil$') -or $members.Count -gt 4096) { throw 'Invalid shader inventory' }
# Keep the original bindings and all other replacements from the base archive.
# See skuza-oss/vodka d6710c42. The newer pack also contains unrelated changes.
$dxrList = Join-Path $root 'scripts/shader-dxr-v080.sha256'
Assert-CiInput $dxrList
if ((Get-FileHash -LiteralPath $DxrArchive -Algorithm SHA256).Hash -ne 'A5AFF08C3E97DFF451F5F7031378986EE25431ABC7934E6FCFE13F7D9730C907') {
    throw 'Unexpected VODKA v0.8.0 archive SHA-256'
}
$dxrMembers = @{}
foreach ($line in Get-Content -LiteralPath $dxrList) {
    $sha,$name = $line.Trim() -split '\s+',2
    if ($sha -cnotmatch '^[0-9a-f]{64}$' -or $name -cnotmatch '^[0-9a-f]{16}\.compute\.dxil$' -or
        !$members.ContainsKey($name) -or $dxrMembers.ContainsKey($name)) {
        throw 'Invalid or duplicate ray-query replacement pin'
    }
    $dxrMembers.Add($name,$sha)
    $members[$name] = $sha
}
if ($dxrMembers.Count -ne 13) { throw 'Incomplete ray-query replacement list' }
[void][IO.Directory]::CreateDirectory($Output)
Copy-Item -LiteralPath $exe -Destination (Join-Path $Output 'vodka.exe')
Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination (Join-Path $Output 'Runner-LICENSE.txt')
$dxr = $null
$archive = [IO.Compression.ZipFile]::OpenRead($ShaderArchive)
try {
    $dxr = [IO.Compression.ZipFile]::OpenRead($DxrArchive)
    $licenses = foreach ($source in @($archive,$dxr)) {
        $reader = [IO.StreamReader]::new($source.GetEntry('LICENSE').Open())
        try { $reader.ReadToEnd() } finally { $reader.Dispose() }
    }
    $notice = "skuza-oss/vodka v0.6.1 (base shaders)" + [Environment]::NewLine + $licenses[0] +
        [Environment]::NewLine + "skuza-oss/vodka v0.8.0 (13 ray-query shaders)" + [Environment]::NewLine + $licenses[1]
    [IO.File]::WriteAllText((Join-Path $Output 'Shaders-LICENSE.txt'),$notice,$utf)
    $zip = [IO.Compression.ZipFile]::Open((Join-Path $Output 'shader-replace.zip'), 'Create')
    try {
        [long]$bytes = 0
        foreach ($name in ($members.Keys | Sort-Object)) {
            $source = if ($dxrMembers.ContainsKey($name)) { $dxr } else { $archive }
            $item = $source.GetEntry("shader-replace/$name")
            if (!$item -or $item.Length -le 0) { throw "Missing shader $name" }
            $bytes += $item.Length
            if ($bytes -gt 256MB) { throw 'Shader set too large' }
            $stream = $item.Open()
            try { $actual = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream)) }
            finally { $stream.Dispose() }
            if ($actual -ne $members[$name]) { throw "Shader digest mismatch for $name" }
            $entry = $zip.CreateEntry("shader-replace/$name",[IO.Compression.CompressionLevel]::Optimal)
            $entry.LastWriteTime = [DateTimeOffset]::new(2000,1,1,0,0,0,[TimeSpan]::Zero)
            $stream = $item.Open()
            try {
                $dest = $entry.Open()
                try { $stream.CopyTo($dest) } finally { $dest.Dispose() }
            } finally { $stream.Dispose() }
        }
    } finally { $zip.Dispose() }
} finally {
    if ($dxr) { $dxr.Dispose() }
    $archive.Dispose()
}
[IO.File]::WriteAllText((Join-Path $Output 'runtimes.json'),($groups | ConvertTo-Json -Depth 6),$utf)
[IO.File]::WriteAllText((Join-Path $Output 'commit.txt'),$Commit,$utf)
$lines = foreach ($name in 'vodka.exe','shader-replace.zip','runtimes.json','commit.txt','Runner-LICENSE.txt','Shaders-LICENSE.txt') {
    (Get-FileHash -LiteralPath (Join-Path $Output $name) -Algorithm SHA256).Hash + '  ' + $name
}
[IO.File]::WriteAllText((Join-Path $Output 'SHA256SUMS.txt'),($lines -join "`n") + "`n",$utf)

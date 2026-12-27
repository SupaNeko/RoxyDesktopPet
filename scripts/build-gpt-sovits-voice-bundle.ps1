[CmdletBinding()]
param(
    [string]$SourceRoot = "D:\code_project\RoxyGPTSoVITS",
    [string]$RoxyModelRoot = "D:\code_project\洛琪希GSV模型260426\RoxyPro（新版）",
    [string]$OutputRoot = "",
    [ValidatePattern('^[0-9]+\.[0-9]+\.[0-9]+$')]
    [string]$BundleVersion = "1.0.2",
    [switch]$ReuseStage,
    [switch]$ReferencesOnly
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$ProjectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot ".."))
if ([string]::IsNullOrWhiteSpace($OutputRoot)) { $OutputRoot = Join-Path $ProjectRoot "artifacts" }
$OutputRoot = [IO.Path]::GetFullPath($OutputRoot)
$StageRoot = Join-Path $OutputRoot "voice-stage"
$VoiceRoot = Join-Path $StageRoot "voice"
$Archive = Join-Path $OutputRoot "RoxyVoice-v2ProPlus-win-x64-cu128-$BundleVersion.zip"
$RuntimeSource = Join-Path $SourceRoot ".runtime\py311-cu128-v1"
$ReferenceSource = Join-Path $ProjectRoot "src-tauri\resources\voice\roxy\references"

if (-not $OutputRoot.StartsWith($ProjectRoot + "\", [StringComparison]::OrdinalIgnoreCase)) {
    throw "输出目录必须在项目内：$OutputRoot"
}
New-Item -ItemType Directory -Force -Path $OutputRoot | Out-Null

# 清单是唯一的打包列表，避免把旧参考或工作文件一起分发。
$ReferenceManifest = Get-Content -LiteralPath (Join-Path $ReferenceSource "manifest.json") -Raw -Encoding UTF8 | ConvertFrom-Json
$ReferenceFiles = @("manifest.json") + @($ReferenceManifest.references | ForEach-Object { $_.file })
if ($ReferenceManifest.version -ne 2 -or $ReferenceManifest.character -ne "roxy" -or
    @($ReferenceFiles | Sort-Object -Unique).Count -ne 9 -or $ReferenceFiles.Count -ne 9) {
    throw "洛琪希语音清单应当列出八条不同的参考音频"
}
foreach ($relative in $ReferenceFiles) {
    if ($relative -ne "manifest.json" -and $relative -notmatch '^[^\\/:.]+/[^\\/:\.]+\.wav$') {
        throw "参考文件路径不正确：$relative"
    }
    if (-not (Test-Path -LiteralPath (Join-Path $ReferenceSource $relative) -PathType Leaf)) {
        throw "缺少参考文件：$relative"
    }
}

function Write-ArchiveHash([string]$Path) {
    $Hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash
    Set-Content -LiteralPath "$Path.sha256" -Value "$Hash  $(Split-Path -Leaf $Path)" -Encoding ascii
    Write-Host "已生成：$Path"
}

if ($ReferencesOnly) {
    # 已有推理运行时的机器只需更新参考，打小包时不检查 CUDA 或复制模型。
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    Add-Type -AssemblyName System.IO.Compression
    $Patch = Join-Path $OutputRoot "RoxyVoice-references-$BundleVersion.zip"
    $Stream = [IO.File]::Create($Patch)
    try {
        $Zip = [IO.Compression.ZipArchive]::new($Stream, [IO.Compression.ZipArchiveMode]::Create, $true, [Text.Encoding]::UTF8)
        try {
            foreach ($relative in $ReferenceFiles) {
                $null = [IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                    $Zip, (Join-Path $ReferenceSource $relative), "voice/references/$relative"
                )
            }
        } finally { $Zip.Dispose() }
    } finally { $Stream.Dispose() }
    Write-ArchiveHash $Patch
    return
}

# 复用暂存区时检查已经拷贝的文件，打包机器无需另外保留一份源模型。
if ($ReuseStage) {
    $RequiredFiles = @("runtime\python.exe", "GPT-SoVITS\api_v2.py", "models\roxy\Roxy_Pro.pth", "models\roxy\Roxy_Pro.ckpt") |
        ForEach-Object { Join-Path $VoiceRoot $_ }
} else {
    $RequiredFiles = @(
        (Join-Path $RuntimeSource "python.exe"),
        (Join-Path $SourceRoot "api_v2.py"),
        (Join-Path $RoxyModelRoot "Roxy_Pro.pth"),
        (Join-Path $RoxyModelRoot "Roxy_Pro.ckpt")
    )
}
foreach ($required in $RequiredFiles) {
    if (-not (Test-Path -LiteralPath $required -PathType Leaf)) { throw "缺少必要文件：$required" }
}

function Remove-VoiceStageItem([string]$Path) {
    $Resolved = (Resolve-Path -LiteralPath $Path).Path
    if ($Resolved -ne $StageRoot -and -not $Resolved.StartsWith($StageRoot + "\", [StringComparison]::OrdinalIgnoreCase)) {
        throw "拒绝清理构建暂存目录外的内容"
    }
    $Cursor = $Resolved
    while ($Cursor -ne $ProjectRoot) {
        if ([string]::IsNullOrEmpty($Cursor) -or
            ((Get-Item -Force -LiteralPath $Cursor).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "构建暂存路径不可包含目录链接"
        }
        $Cursor = Split-Path -Parent $Cursor
    }
    Remove-Item -LiteralPath $Resolved -Recurse -Force
}

function Copy-Tree([string]$Source, [string]$Destination, [string[]]$Excluded = @()) {
    $arguments = @($Source, $Destination, "/E", "/NFL", "/NDL", "/NJH", "/NJS", "/NP", "/XJ", "/XF", "*.log", ".env", ".env.*")
    if ($Excluded.Count -gt 0) { $arguments += "/XD"; $arguments += $Excluded }
    & robocopy.exe @arguments | Out-Null
    if ($LASTEXITCODE -gt 7) { throw "复制目录失败（$LASTEXITCODE）：$Source" }
}

if (-not $ReuseStage) {
    if (Test-Path -LiteralPath $StageRoot) {
        Remove-VoiceStageItem $StageRoot
    }
    New-Item -ItemType Directory -Force -Path $VoiceRoot | Out-Null

    Copy-Tree $RuntimeSource (Join-Path $VoiceRoot "runtime")
    Copy-Tree $SourceRoot (Join-Path $VoiceRoot "GPT-SoVITS") @(
        (Join-Path $SourceRoot ".git"),
        (Join-Path $SourceRoot ".downloads"),
        (Join-Path $SourceRoot ".runtime"),
        (Join-Path $SourceRoot ".runtime-tools")
    )

    $Pretrained = Join-Path $VoiceRoot "GPT-SoVITS\GPT_SoVITS\pretrained_models"
    $AllowedPretrained = @(
        "chinese-roberta-wwm-ext-large",
        "chinese-hubert-base",
        "fast_langdetect",
        "s1v3.ckpt",
        "sv",
        "v2Pro"
    )
    Get-ChildItem -LiteralPath $Pretrained -Force | Where-Object {
        $AllowedPretrained -notcontains $_.Name
    } | ForEach-Object {
        Remove-VoiceStageItem $_.FullName
    }

    $ModelDestination = Join-Path $VoiceRoot "models\roxy"
    New-Item -ItemType Directory -Force -Path $ModelDestination | Out-Null
    Copy-Item -LiteralPath (Join-Path $RoxyModelRoot "Roxy_Pro.pth") -Destination $ModelDestination
    Copy-Item -LiteralPath (Join-Path $RoxyModelRoot "Roxy_Pro.ckpt") -Destination $ModelDestination
}

# 复用大模型和 Python 环境时仍要刷新全部参考。清理仅限构建暂存目录。
$StagedReferences = Join-Path $VoiceRoot "references"
if (Test-Path -LiteralPath $StagedReferences) {
    Remove-VoiceStageItem $StagedReferences
}
foreach ($relative in $ReferenceFiles) {
    $Destination = Join-Path $StagedReferences $relative
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $Destination) | Out-Null
    Copy-Item -LiteralPath (Join-Path $ReferenceSource $relative) -Destination $Destination
}

$ConfigRoot = Join-Path $VoiceRoot "config"
New-Item -ItemType Directory -Force -Path $ConfigRoot | Out-Null
$Config = @"
custom:
  bert_base_path: GPT_SoVITS/pretrained_models/chinese-roberta-wwm-ext-large
  cnhuhbert_base_path: GPT_SoVITS/pretrained_models/chinese-hubert-base
  device: cuda
  is_half: true
  t2s_weights_path: ../models/roxy/Roxy_Pro.ckpt
  version: v2ProPlus
  vits_weights_path: ../models/roxy/Roxy_Pro.pth
"@
[IO.File]::WriteAllText((Join-Path $ConfigRoot "tts_infer.yaml"), $Config, [Text.UTF8Encoding]::new($false))

$Manifest = [ordered]@{
    bundle_version = $BundleVersion
    model_version = "v2ProPlus"
    source_commit = "48b1a0169a28582a8984402f82cf438d3bfa6aca"
    python = "runtime/python.exe"
    api_entry = "GPT-SoVITS/api_v2.py"
    config = "config/tts_infer.yaml"
    references = "references"
    torch = "2.7.0+cu128"
}
[IO.File]::WriteAllText((Join-Path $VoiceRoot "manifest.json"), ($Manifest | ConvertTo-Json), [Text.UTF8Encoding]::new($false))

& (Join-Path $VoiceRoot "runtime\python.exe") -c "import torch; assert torch.__version__ == '2.7.0+cu128'; assert torch.cuda.is_available(); print(torch.cuda.get_device_name(0))"
if ($LASTEXITCODE -ne 0) { throw "打包的 CUDA 环境自检失败。" }

if (Test-Path -LiteralPath $Archive) {
    Remove-Item -LiteralPath $Archive -Force
}
Push-Location $StageRoot
try {
    # 必须用系统自带的 bsdtar：Git Bash 的 /usr/bin/tar 会把 D:\ 开头的
    # 路径当成 rsh 远程主机（"Cannot connect to D: resolve failed"）。
    & (Join-Path $env:SystemRoot "System32\tar.exe") -a -c -f $Archive --exclude "*.log" --exclude ".env" --exclude ".env.*" "voice"
    if ($LASTEXITCODE -ne 0) { throw "语音扩展压缩失败。" }
} finally {
    Pop-Location
}

Write-ArchiveHash $Archive
Write-Host "请解压到 RoxyDesktopPet.exe 所在目录，确保程序旁存在 voice\manifest.json。"

# Checks how an executable built with use-system-tesseract against vcpkg links
# Tesseract and the C runtime, by listing the DLLs it imports. Needs dumpbin
# on PATH (MSVC developer environment).
#
# What is expected follows from the triplet:
#
#   <arch>-windows-static-md   no Tesseract or Leptonica DLL, C runtime DLLs
#   <arch>-windows-static      no Tesseract or Leptonica DLL, no C runtime DLL
#   <arch>-windows             the Tesseract DLL
param(
    [Parameter(Mandatory = $true)]
    [string]$Exe,

    [Parameter(Mandatory = $true)]
    [string]$Triplet
)

$ErrorActionPreference = 'Stop'

if (-not (Test-Path $Exe)) {
    throw "$Exe does not exist"
}

$output = dumpbin /nologo /dependents $Exe
if ($LASTEXITCODE -ne 0) {
    throw "dumpbin failed for $Exe"
}

$dlls = @($output |
    Select-String -Pattern '^\s+(\S+\.dll)\s*$' |
    ForEach-Object { $_.Matches[0].Groups[1].Value.ToLower() } |
    Sort-Object -Unique)

Write-Host "$Exe imports: $($dlls -join ', ')"

$ocrDlls = @($dlls | Where-Object { $_ -match '^(tesseract|leptonica)' })
$runtimeDlls = @($dlls | Where-Object { $_ -match '^(vcruntime|msvcp|ucrtbase|api-ms-win-crt-)' })

if ($Triplet -match '-static') {
    if ($ocrDlls.Count -gt 0) {
        throw "$Exe imports $($ocrDlls -join ', '), expected Tesseract to be linked statically"
    }
} elseif (-not ($ocrDlls | Where-Object { $_ -match '^tesseract' })) {
    throw "$Exe does not import the Tesseract DLL"
}

if ($Triplet -match '-static$') {
    if ($runtimeDlls.Count -gt 0) {
        throw "$Exe imports the dynamic C runtime: $($runtimeDlls -join ', ')"
    }
} elseif ($runtimeDlls.Count -eq 0) {
    throw "$Exe does not import the dynamic C runtime"
}

Write-Host "Linked as expected for $Triplet."

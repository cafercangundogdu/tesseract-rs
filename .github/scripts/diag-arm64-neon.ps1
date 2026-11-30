# Temporary. Collects facts about the Windows ARM64 link failure of
# Tesseract 5.5.5: which ARM macros the compiler has, what removes them, and
# whether the NEON sources compile with MSVC. Prints only, never fails.
$ErrorActionPreference = 'Continue'

$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$work = Join-Path $env:RUNNER_TEMP 'neon-diag'
New-Item -ItemType Directory -Force -Path $work | Out-Null

function Section([string]$Title) {
    Write-Host ''
    Write-Host '=================================================================='
    Write-Host "== [$(Get-Date -Format HH:mm:ss)] $Title"
    Write-Host '=================================================================='
}

$macros = @('__ARM_ARCH_ISA_A64', '__ARM_NEON', '__aarch64__', '_M_ARM64',
    '__ARM_ARCH', '__ARM_64BIT_STATE', '__ARM_FEATURE_DOTPROD', '__arm__', '_M_ARM64EC')
$keyMacros = @('__ARM_ARCH_ISA_A64', '__ARM_NEON', '__aarch64__', '_M_ARM64')

function New-ProbeBlock {
    param([string]$Tag, [string[]]$Names)
    $lines = @()
    foreach ($m in $Names) {
        $lines += "#ifdef $m"
        $lines += "#pragma message(`"PROBE [$Tag] $m = <`" PROBE_STR($m) `">`")"
        $lines += '#else'
        $lines += "#pragma message(`"PROBE [$Tag] $m is not defined`")"
        $lines += '#endif'
    }
    return $lines
}

function New-ProbeSource {
    param([string]$Path, [string[]]$Includes, [bool]$Before, [string[]]$Names)
    $lines = @('#define PROBE_STR2(x) #x', '#define PROBE_STR(x) PROBE_STR2(x)')
    if ($Before) {
        $lines += (New-ProbeBlock -Tag 'before any include' -Names $Names)
    }
    foreach ($inc in $Includes) {
        $lines += "#include $inc"
    }
    if ($Includes.Count -gt 0) {
        $lines += (New-ProbeBlock -Tag 'after the includes' -Names $Names)
    }
    $lines += 'int probe_function() { return 0; }'
    Set-Content -Path $Path -Value $lines -Encoding ascii
}

function Invoke-Cl {
    param([string]$Title, [string[]]$Arguments, [string]$Show = 'PROBE|error|warning', [string]$Obj = '')
    Write-Host ''
    Write-Host "--- $Title"
    Write-Host "    cl $($Arguments -join ' ')"
    if ($Obj) {
        Remove-Item $Obj -ErrorAction SilentlyContinue
    }
    $out = @(& cl @Arguments 2>&1 | ForEach-Object { "$_" })
    $code = $LASTEXITCODE
    $shown = @($out | Where-Object { $_ -match $Show })
    $shown | Select-Object -First 30 | ForEach-Object { Write-Host "    $_" }
    if ($shown.Count -gt 30) {
        Write-Host "    ... $($shown.Count - 30) more lines"
    }
    Write-Host "    exit code $code"
    if ($Obj -and ($code -eq 0) -and (Test-Path $Obj)) {
        $syms = @(& dumpbin /nologo /symbols $Obj 2>&1 | ForEach-Object { "$_" } | Where-Object { $_ -match 'NEON' })
        Write-Host "    symbols with NEON in the name: $($syms.Count)"
        $syms | Select-Object -First 30 | ForEach-Object { Write-Host "      $($_.Trim())" }
    }
}

# Headers that try to hide the macro. The second one first includes what
# might define it.
$undef = Join-Path $work 'undef.h'
Set-Content -Path $undef -Encoding ascii -Value @('#undef __ARM_ARCH_ISA_A64')
$undefAfter = Join-Path $work 'undef_after.h'
Set-Content -Path $undefAfter -Encoding ascii -Value @(
    '#include <cstdlib>', '#include <numeric>', '#include <vector>', '#include <string>',
    '#include <memory>', '#include <algorithm>', '#include <iostream>', '#include <cstring>',
    '#include <cmath>', '#include <intrin.h>', '#undef __ARM_ARCH_ISA_A64')
$undefFwd = $undef -replace '\\', '/'
$undefAfterFwd = $undefAfter -replace '\\', '/'

Write-Host "PowerShell $($PSVersionTable.PSVersion), work directory $work"

# ---------------------------------------------------------------------------
Section 'A. CMake with the generator arguments the cmake crate uses'
# Runs before the developer environment is loaded, like the real build.

& cmake --version | Select-Object -First 1 | ForEach-Object { Write-Host $_ }

$cmakeSrc = Join-Path $work 'cmake-src'
New-Item -ItemType Directory -Force -Path $cmakeSrc | Out-Null
$cmakeLists = @'
cmake_minimum_required(VERSION 3.22)
project(probe CXX)
message(STATUS "PROBE CMAKE_SYSTEM_NAME=<${CMAKE_SYSTEM_NAME}> CMAKE_SYSTEM_PROCESSOR=<${CMAKE_SYSTEM_PROCESSOR}> CMAKE_HOST_SYSTEM_PROCESSOR=<${CMAKE_HOST_SYSTEM_PROCESSOR}> CMAKE_CROSSCOMPILING=<${CMAKE_CROSSCOMPILING}>")
if(CMAKE_SYSTEM_PROCESSOR MATCHES "arm64|aarch64.*|AARCH64.*")
  message(STATUS "PROBE the pattern Tesseract uses for NEON matches")
else()
  message(STATUS "PROBE the pattern Tesseract uses for NEON does not match")
endif()
add_library(probe STATIC probe.cpp)
target_precompile_headers(probe PRIVATE <vector> <string> <memory> <algorithm> <iostream> <cstdlib> <cstring> <cmath>)
'@
Set-Content -Path (Join-Path $cmakeSrc 'CMakeLists.txt') -Value $cmakeLists -Encoding ascii

$cmakeProbe = @('#define PROBE_STR2(x) #x', '#define PROBE_STR(x) PROBE_STR2(x)')
$cmakeProbe += (New-ProbeBlock -Tag 'top of the file, after the precompiled header' -Names $keyMacros)
$cmakeProbe += @('#include <cstdlib>', '#include <numeric>', '#include <cstdint>')
$cmakeProbe += (New-ProbeBlock -Tag 'after cstdlib numeric cstdint' -Names $keyMacros)
$cmakeProbe += 'int probe_function() { return 0; }'
Set-Content -Path (Join-Path $cmakeSrc 'probe.cpp') -Value $cmakeProbe -Encoding ascii

function Invoke-CMakeProbe {
    param([string]$Name, [string]$CxxFlags, [string[]]$Defines, [bool]$Build)
    $bld = Join-Path $work "cmake-$Name"
    $configure = @('-S', $cmakeSrc, '-B', $bld, '-G', 'Visual Studio 18 2026', '-Thost=x64', '-AARM64',
        "-DCMAKE_CXX_FLAGS=$CxxFlags") + $Defines
    Write-Host ''
    Write-Host "--- cmake variant '$Name'"
    Write-Host "    cmake $($configure -join ' ')"
    $out = @(& cmake @configure 2>&1 | ForEach-Object { "$_" })
    $code = $LASTEXITCODE
    $out | Where-Object { $_ -match 'PROBE|CMake Error|CMake Warning|compiler identification|not used by the project' } |
        ForEach-Object { Write-Host "    $_" }
    Write-Host "    configure exit code $code"
    if (-not $Build) {
        return
    }
    $vcxproj = Join-Path $bld 'probe.vcxproj'
    if (Test-Path $vcxproj) {
        Select-String -Path $vcxproj -Pattern 'ForcedIncludeFiles|UndefinePreprocessorDefinitions|<PrecompiledHeader|AdditionalOptions|LanguageStandard' |
            ForEach-Object { $_.Line.Trim() } | Sort-Object -Unique |
            ForEach-Object { Write-Host "    vcxproj: $_" }
    }
    $buildArgs = @('--build', $bld, '--config', 'Release', '--', '/nologo', '/v:detailed')
    $out = @(& cmake @buildArgs 2>&1 | ForEach-Object { "$_" })
    $code = $LASTEXITCODE
    $out | Where-Object { $_ -match 'PROBE|CL\.exe /|: error |: fatal error ' } |
        ForEach-Object { Write-Host "    $($_.Trim())" }
    Write-Host "    build exit code $code"
}

$none = @()
Invoke-CMakeProbe -Name 'plain' -CxxFlags '/EHsc /std:c++17' -Defines $none -Build $true
Invoke-CMakeProbe -Name 'u' -CxxFlags '/EHsc /std:c++17 /U__ARM_ARCH_ISA_A64' -Defines $none -Build $true
Invoke-CMakeProbe -Name 'fi' -CxxFlags "/EHsc /std:c++17 /FI$undefFwd" -Defines $none -Build $true
Invoke-CMakeProbe -Name 'fi-after' -CxxFlags "/EHsc /std:c++17 /FI$undefAfterFwd" -Defines $none -Build $true
Invoke-CMakeProbe -Name 'processor' -CxxFlags '/EHsc /std:c++17' `
    -Defines @('-DCMAKE_SYSTEM_PROCESSOR=arm64') -Build $false
Invoke-CMakeProbe -Name 'name-and-processor' -CxxFlags '/EHsc /std:c++17' `
    -Defines @('-DCMAKE_SYSTEM_NAME=Windows', '-DCMAKE_SYSTEM_PROCESSOR=arm64') -Build $false

# ---------------------------------------------------------------------------
Section 'B. The compiler the build uses (x64 hosted, ARM64 target)'

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$vs = $null
if (Test-Path $vswhere) {
    $vs = & $vswhere -latest -products * -property installationPath | Select-Object -First 1
}
if (-not $vs) {
    $vs = 'C:\Program Files\Microsoft Visual Studio\18\Enterprise'
}
Write-Host "Visual Studio: $vs"
$vcvars = Join-Path $vs 'VC\Auxiliary\Build\vcvarsall.bat'
foreach ($arch in @('x64_arm64', 'arm64')) {
    $envLines = cmd /c "call `"$vcvars`" $arch >nul 2>&1 && set"
    foreach ($line in $envLines) {
        if ($line -match '^([^=]+)=(.*)$') {
            Set-Item -LiteralPath "env:$($Matches[1])" -Value $Matches[2]
        }
    }
    if (Get-Command cl -ErrorAction SilentlyContinue) {
        Write-Host "vcvarsall $arch loaded"
        break
    }
}
$clPath = (Get-Command cl -ErrorAction SilentlyContinue).Source
Write-Host "cl: $clPath"
if (-not $clPath) {
    Write-Host 'cl.exe not found, nothing more to do'
    exit 0
}
& cl 2>&1 | Select-Object -First 1 | ForEach-Object { Write-Host "$_" }

# ---------------------------------------------------------------------------
Section 'C. Headers that mention the macros'

$dirs = @()
if ($env:VCToolsInstallDir) {
    $dirs += (Join-Path $env:VCToolsInstallDir 'include')
}
if ($env:WindowsSdkDir -and $env:WindowsSDKVersion) {
    foreach ($sub in @('ucrt', 'um', 'shared')) {
        $dirs += (Join-Path $env:WindowsSdkDir "Include\$($env:WindowsSDKVersion)$sub")
    }
}
foreach ($d in $dirs) {
    if (-not (Test-Path $d)) {
        Write-Host "missing: $d"
        continue
    }
    $hits = @(Get-ChildItem -Path $d -File -Recurse -ErrorAction SilentlyContinue |
        Select-String -Pattern '__ARM_ARCH_ISA_A64|define\s+__ARM_NEON\b|define\s+__aarch64__' -Context 6, 1 -ErrorAction SilentlyContinue)
    Write-Host "$d : $($hits.Count) matching lines"
    $hits | Select-Object -First 8 | ForEach-Object { Write-Host ($_ | Out-String -Width 250).TrimEnd() }
}

# ---------------------------------------------------------------------------
Section 'D. Macros as the compiler sees them'

$zs = @('/nologo', '/Zs', '/EHsc', '/std:c++20', '/MD', '/utf-8', '/O2', '/W3')

$p0 = Join-Path $work 'probe_none.cpp'
New-ProbeSource -Path $p0 -Includes @() -Before $true -Names $macros
Invoke-Cl -Title 'no include, flags as in the build' -Arguments ($zs + @($p0))
Invoke-Cl -Title 'no include, /U__ARM_ARCH_ISA_A64' -Arguments ($zs + @('/U__ARM_ARCH_ISA_A64', $p0))
Invoke-Cl -Title 'no include, /FI of a header with #undef' -Arguments ($zs + @("/FI$undef", $p0))

$headers = @('<cstddef>', '<cstdint>', '<cstdlib>', '<cstring>', '<cmath>', '<numeric>', '<utility>',
    '<string>', '<vector>', '<memory>', '<algorithm>', '<iostream>', '<intrin.h>', '<arm_neon.h>')
$n = 0
foreach ($h in $headers) {
    $n++
    $p = Join-Path $work "probe_header_$n.cpp"
    New-ProbeSource -Path $p -Includes @($h) -Before $false -Names $keyMacros
    Invoke-Cl -Title "after $h alone" -Arguments ($zs + @($p))
}

$std = @('<cstdlib>', '<numeric>', '<cstdint>', '<cstdio>', '<cstring>', '<string>', '<vector>',
    '<cassert>', '<climits>', '<cmath>', '<algorithm>', '<utility>', '<cstdarg>')
$pStd = Join-Path $work 'probe_std.cpp'
New-ProbeSource -Path $pStd -Includes $std -Before $true -Names $keyMacros
Invoke-Cl -Title 'the standard headers simddetect.cpp pulls in' -Arguments ($zs + @($pStd))
Invoke-Cl -Title 'the same with /U__ARM_ARCH_ISA_A64' -Arguments ($zs + @('/U__ARM_ARCH_ISA_A64', $pStd))
Invoke-Cl -Title 'the same with /FI of a header with #undef' -Arguments ($zs + @("/FI$undef", $pStd))
Invoke-Cl -Title 'the same with /FI of a header that includes first and then has #undef' `
    -Arguments ($zs + @("/FI$undefAfter", $pStd))

Write-Host ''
Write-Host '--- cl /EP /PD (all macro definitions), lines that mention ARM, aarch or NEON'
$empty = Join-Path $work 'empty.cpp'
Set-Content -Path $empty -Value @('') -Encoding ascii
& cl /nologo /EP /PD $empty 2>&1 | ForEach-Object { "$_" } | Where-Object { $_ -match 'ARM|aarch|NEON' } |
    Select-Object -First 40 | ForEach-Object { Write-Host "    $_" }

# ---------------------------------------------------------------------------
Section 'E. The Tesseract sources'

$url = (Select-String -Path (Join-Path $repo 'build.rs') -Pattern 'https://github.com/tesseract-ocr/tesseract/archive/[^"]+').Matches[0].Value
Write-Host "Downloading $url"
$zip = Join-Path $work 'tesseract.zip'
& curl.exe -fsSL --retry 3 -o $zip $url
Expand-Archive -Path $zip -DestinationPath (Join-Path $work 'src') -Force
$tess = (Get-ChildItem (Join-Path $work 'src') -Directory | Select-Object -First 1).FullName
Write-Host "Sources: $tess"
if (-not $tess) {
    Write-Host 'no sources, nothing more to do'
    exit 0
}

# CMake generates this header.
$gen = Join-Path $work 'gen'
New-Item -ItemType Directory -Force -Path (Join-Path $gen 'tesseract') | Out-Null
Set-Content -Path (Join-Path $gen 'tesseract\version.h') -Encoding ascii -Value @(
    '#define TESSERACT_MAJOR_VERSION 5', '#define TESSERACT_MINOR_VERSION 5',
    '#define TESSERACT_MICRO_VERSION 5', '#define TESSERACT_VERSION 0x050505',
    '#define TESSERACT_VERSION_STR "5.5.5"')

$inc = @("/I$gen", "/I$tess\include", "/I$tess\src\arch", "/I$tess\src\ccutil", "/I$tess\src\lstm")
$defs = @('/D_CRT_SECURE_NO_WARNINGS', '/D_USE_MATH_DEFINES', '/DNOMINMAX')
$common = @('/nologo', '/c', '/EHsc', '/std:c++20', '/MD', '/utf-8', '/O2', '/W0') + $defs + $inc
$base = $common + @('/DFAST_FLOAT')
$archDir = Join-Path $tess 'src\arch'

# ---------------------------------------------------------------------------
Section 'F. Do the NEON sources compile with this compiler?'

foreach ($name in @('dotproductneon', 'functionsneon', 'intsimdmatrixneon')) {
    $src = Join-Path $archDir "$name.cpp"
    $obj = Join-Path $work "$name.obj"
    Invoke-Cl -Title "$name.cpp, flags as in the build" -Arguments ($base + @("/Fo$obj", $src)) -Obj $obj
    Invoke-Cl -Title "$name.cpp, /D__ARM_NEON" -Arguments ($base + @('/D__ARM_NEON', "/Fo$obj", $src)) -Obj $obj
    Invoke-Cl -Title "$name.cpp, /D__ARM_NEON /D__aarch64__" `
        -Arguments ($base + @('/D__ARM_NEON', '/D__aarch64__', "/Fo$obj", $src)) -Obj $obj
}

# ---------------------------------------------------------------------------
Section 'G. simddetect.cpp: which variants refer to the NEON functions?'

$simd = Join-Path $archDir 'simddetect.cpp'

$pSimd = Join-Path $work 'probe_simddetect.cpp'
$simdProbe = @('#define PROBE_STR2(x) #x', '#define PROBE_STR(x) PROBE_STR2(x)',
    '#include <cstdlib>', '#include <numeric>', '#include "dotproduct.h"', '#include "functions.h"',
    '#include "intsimdmatrix.h"', '#include "params.h"', '#include "simddetect.h"', '#include "tprintf.h"')
$simdProbe += (New-ProbeBlock -Tag 'after the includes of simddetect.cpp' -Names $macros)
Set-Content -Path $pSimd -Value $simdProbe -Encoding ascii
$obj = Join-Path $work 'probe_simddetect.obj'
Invoke-Cl -Title 'macros after the includes of simddetect.cpp' -Arguments ($base + @("/Fo$obj", $pSimd))

$obj = Join-Path $work 'simddetect.obj'
Invoke-Cl -Title 'simddetect.cpp, flags as in the build' -Arguments ($base + @("/Fo$obj", $simd)) -Obj $obj
Invoke-Cl -Title 'simddetect.cpp, /U__ARM_ARCH_ISA_A64' `
    -Arguments ($base + @('/U__ARM_ARCH_ISA_A64', "/Fo$obj", $simd)) -Obj $obj
Invoke-Cl -Title 'simddetect.cpp, /FI of a header with #undef' `
    -Arguments ($base + @("/FI$undef", "/Fo$obj", $simd)) -Obj $obj
Invoke-Cl -Title 'simddetect.cpp, /FI of a header that includes first and then has #undef' `
    -Arguments ($base + @("/FI$undefAfter", "/Fo$obj", $simd)) -Obj $obj
Invoke-Cl -Title 'simddetect.cpp without FAST_FLOAT' -Arguments ($common + @("/Fo$obj", $simd)) -Obj $obj

# The same with a precompiled header, set up the way CMake does it.
$pchHdr = Join-Path $work 'cmake_pch.hxx'
Set-Content -Path $pchHdr -Encoding ascii -Value @(
    '#include <vector>', '#include <string>', '#include <memory>', '#include <algorithm>',
    '#include <iostream>', '#include <cstdlib>', '#include <cstring>', '#include <cmath>')
$pchSrc = Join-Path $work 'cmake_pch.cxx'
Set-Content -Path $pchSrc -Encoding ascii -Value @('/* generated by CMake */')

function Invoke-PchCase {
    param([string]$Name, [string[]]$Before, [string[]]$After)
    $pch = Join-Path $work "pch_$Name.pch"
    $pchObj = Join-Path $work "pch_$Name.obj"
    $obj = Join-Path $work "simddetect_pch_$Name.obj"
    Invoke-Cl -Title "precompiled header '$Name': create" `
        -Arguments ($base + $Before + @("/FI$pchHdr", "/Yc$pchHdr", "/Fp$pch") + $After + @("/Fo$pchObj", $pchSrc))
    Invoke-Cl -Title "precompiled header '$Name': simddetect.cpp" `
        -Arguments ($base + $Before + @("/FI$pchHdr", "/Yu$pchHdr", "/Fp$pch") + $After + @("/Fo$obj", $simd)) -Obj $obj
}

Invoke-PchCase -Name 'plain' -Before $none -After $none
Invoke-PchCase -Name 'u' -Before @('/U__ARM_ARCH_ISA_A64') -After $none
Invoke-PchCase -Name 'fi-first' -Before @("/FI$undef") -After $none
Invoke-PchCase -Name 'fi-after-first' -Before @("/FI$undefAfter") -After $none
Invoke-PchCase -Name 'fi-last' -Before $none -After @("/FI$undef")

Section 'done'
exit 0

# SPDX-FileCopyrightText: 2026 Clanto Services srls <info@clanto.it>
# SPDX-License-Identifier: AGPL-3.0-only OR Apache-2.0
param(
    [Parameter(Mandatory)]
    [ValidateSet('x86', 'x86_64', 'aarch64')]
    [string] $Arch
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

# libclang must match the host Rust toolchain, including the i686 build scripts.
# SHA-256 values match microsoft/winget-pkgs manifests/l/LLVM/LLVM/15.0.6.
$version = '15.0.6'
$platform = @{ x86 = 'win32'; x86_64 = 'win64'; aarch64 = 'woa64' }[$Arch]
$checksums = @{
    win32 = 'c65efa5d79256162bca1d8f444b8d0816ef57c549e0d5fa5f4a6778b234a19de'
    win64 = '22e2f2c38be4c44db7a1e9da5e67de2a453c5b4be9cf91e139592a63877ac0a2'
    woa64 = '79d18b9498d7a6c36114f0277c83c91caf9258194c683a73e5886b68b4d304d1'
}
$file = "LLVM-$version-$platform.exe"
$archive = Join-Path $env:RUNNER_TEMP $file
$root = Join-Path $env:RUNNER_TEMP "llvm-$platform"
Invoke-WebRequest -Uri "https://github.com/llvm/llvm-project/releases/download/llvmorg-$version/$file" -OutFile $archive
if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $checksums[$platform]) {
    throw "Invalid SHA-256 for $file"
}
& 7z x $archive "-o$root" -y
if ($LASTEXITCODE -ne 0 -or !(Test-Path "$root\bin\libclang.dll")) {
    throw "Failed to extract libclang from $file"
}
Remove-Item -LiteralPath $archive
"LLVM_PATH=$root" >> $env:GITHUB_ENV
# clang-sys ignores PATH and would pick the LLVM preinstalled in Program Files.
"LIBCLANG_PATH=$root\bin" >> $env:GITHUB_ENV
"$root\bin" >> $env:GITHUB_PATH

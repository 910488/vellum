# Shared build provenance helpers. build-main.ps1 is the shipped entry
# point; this file holds the pure git/file checks it runs.

function Get-VellumFileSha256([string] $Path) {
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        return $null
    }
    (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Get-VellumSourceFingerprint([string] $Repo) {
    $tracked = @(& git -C $Repo ls-files -- Cargo.toml Cargo.lock crates src-tauri/Cargo.toml src-tauri/src third_party/codex-0.150 | Sort-Object)
    if ($LASTEXITCODE -ne 0 -or $tracked.Count -eq 0) {
        throw "unable to enumerate source files"
    }
    $material = ($tracked | ForEach-Object {
        $path = Join-Path $Repo $_
        "$_`0$(Get-VellumFileSha256 $path)`n"
    }) -join ""
    $hasher = [Security.Cryptography.SHA256]::Create()
    try {
        $digest = $hasher.ComputeHash([Text.Encoding]::UTF8.GetBytes($material))
    } finally {
        $hasher.Dispose()
    }
    (([BitConverter]::ToString($digest) -replace '-', '').ToLowerInvariant()).Substring(0, 12)
}

function Get-VellumWorktreeStatus([string] $Worktree) {
    $head = (& git -C $Worktree rev-parse HEAD).Trim()
    if ($LASTEXITCODE -ne 0 -or -not $head) {
        throw "unable to resolve HEAD in $Worktree"
    }
    $branch = (& git -C $Worktree rev-parse --abbrev-ref HEAD).Trim()
    $dirty = @(& git -C $Worktree status --short)
    [pscustomobject]@{
        Worktree = $Worktree
        Head = $head
        Branch = $branch
        Dirty = @($dirty)
        Clean = ($dirty.Count -eq 0)
    }
}

function Resolve-VellumBuildSource {
    param(
        [Parameter(Mandatory = $true)]
        [string] $InvokingWorktree,
        [string] $SourceWorktree,
        [string] $ExpectedRef = "origin/main",
        [switch] $AllowDevelopment,
        [switch] $FetchRemote
    )

    if ($FetchRemote) {
        & git -C $InvokingWorktree fetch --prune origin
        if ($LASTEXITCODE -ne 0) {
            throw "git fetch --prune origin failed with exit code $LASTEXITCODE"
        }
    }

    $expected = (& git -C $InvokingWorktree rev-parse $ExpectedRef).Trim()
    if ($LASTEXITCODE -ne 0 -or -not $expected) {
        throw "unable to resolve expected source ref $ExpectedRef"
    }

    $resolvedWorktree = $SourceWorktree
    if (-not $resolvedWorktree) {
        $resolvedWorktree = (& git -C $InvokingWorktree for-each-ref --format="%(worktreepath)" refs/heads/main).Trim()
        if (-not $resolvedWorktree -or -not (Test-Path -LiteralPath $resolvedWorktree -PathType Container)) {
            throw "The main branch is not checked out in a worktree. Create a clean main worktree or pass -SourceWorktree."
        }
    } elseif (-not (Test-Path -LiteralPath $resolvedWorktree -PathType Container)) {
        throw "Source worktree does not exist: $resolvedWorktree"
    }

    $status = Get-VellumWorktreeStatus $resolvedWorktree
    $isMainBranch = $status.Branch -eq "main"
    $detachedAtExpected = ($status.Branch -eq "HEAD") -and ($status.Head -eq $expected)
    $matchesExpected = $status.Head -eq $expected

    if (-not $status.Clean) {
        throw "Source worktree is dirty; refusing to build. Commit or discard local changes first. Worktree: $($status.Worktree)"
    }

    $originMain = (& git -C $InvokingWorktree rev-parse origin/main).Trim()
    if ($LASTEXITCODE -ne 0 -or -not $originMain) {
        throw "unable to resolve origin/main; fetch origin or pass a development source"
    }

    # Formal main releases are pinned to origin/main independently of the
    # caller-supplied ExpectedRef. A clean local `main` (or any other custom
    # ref) can only produce a development artifact.
    $formalMainSource = ($ExpectedRef -eq "origin/main") -and ($status.Head -eq $originMain)
    $onMainCheckout = $isMainBranch -or $detachedAtExpected

    $releaseKind = $null
    if ($formalMainSource -and $onMainCheckout -and -not $AllowDevelopment) {
        $releaseKind = "main"
    } elseif ($AllowDevelopment) {
        $releaseKind = "development"
    } elseif (-not $matchesExpected) {
        throw "Source worktree HEAD $($status.Head) does not match $ExpectedRef ($expected) on a clean main checkout. Pass -AllowDevelopment for a named repair worktree (artifact will not be labeled a main release)."
    } else {
        throw "Source ref '$ExpectedRef' is not origin/main (origin/main=$originMain). Custom refs can only produce development artifacts; pass -AllowDevelopment."
    }

    if ($releaseKind -eq "main" -and (-not $formalMainSource -or $status.Head -ne $originMain)) {
        throw "Main-release builds require HEAD to equal origin/main ($originMain); got ref $ExpectedRef commit $($status.Head)"
    }

    [pscustomobject]@{
        SourceRef = $ExpectedRef
        ExpectedCommit = $expected
        OriginMainCommit = $originMain
        SourceWorktree = $status.Worktree
        Commit = $status.Head
        Branch = $status.Branch
        Clean = $true
        ReleaseKind = $releaseKind
        MainRelease = ($releaseKind -eq "main")
        SourceFingerprint = (Get-VellumSourceFingerprint $status.Worktree)
    }
}

function Get-VellumArtifactLayout {
    param(
        [Parameter(Mandatory = $true)]
        [string] $PrimaryWorktree,
        [Parameter(Mandatory = $true)]
        [string] $ReleaseKind,
        [Parameter(Mandatory = $true)]
        [string] $Commit
    )

    if ($ReleaseKind -notin @("main", "development")) {
        throw "unknown release kind '$ReleaseKind'"
    }
    $kindRoot = Join-Path $PrimaryWorktree "artifacts\$ReleaseKind"
    $commitRoot = Join-Path $kindRoot $Commit
    [pscustomobject]@{
        KindRoot = $kindRoot
        CommitRoot = $commitRoot
        TargetDir = Join-Path $commitRoot "target"
        CommitManifest = Join-Path $commitRoot "build-info.json"
        PointerManifest = Join-Path $kindRoot "build-info.json"
    }
}

function New-VellumBuildInfo {
    param(
        [Parameter(Mandatory = $true)]
        $Source,
        [Parameter(Mandatory = $true)]
        [string] $Version,
        [string] $Executable,
        [string] $Installer,
        [string[]] $Bundles,
        [string] $Target,
        [string] $Renderer,
        [string] $BuiltAt
    )

    if (-not $BuiltAt) {
        $BuiltAt = (Get-Date).ToUniversalTime().ToString("o")
    }

    $info = [ordered]@{
        sourceRef = $Source.SourceRef
        commit = $Source.Commit
        expectedCommit = $Source.ExpectedCommit
        originMainCommit = $Source.OriginMainCommit
        branch = $Source.Branch
        clean = [bool]$Source.Clean
        releaseKind = $Source.ReleaseKind
        mainRelease = [bool]$Source.MainRelease
        builtAt = $BuiltAt
        version = $Version
        sourceWorktree = $Source.SourceWorktree
        sourceFingerprint = $Source.SourceFingerprint
        renderer = $Renderer
        target = $Target
        executable = $Executable
        executableSha256 = if ($Executable) { Get-VellumFileSha256 $Executable } else { $null }
        installer = $Installer
        installerSha256 = if ($Installer) { Get-VellumFileSha256 $Installer } else { $null }
        bundles = @($Bundles)
    }
    return $info
}

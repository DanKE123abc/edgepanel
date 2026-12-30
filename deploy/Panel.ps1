param(
    [string]$Target = 'edgepanel-host',
    [switch]$ShowLogin
)
$ErrorActionPreference = 'Stop'
$common = @('-o', 'BatchMode=yes', '-o', 'ConnectTimeout=10', '-o', 'ServerAliveInterval=10', '-o', 'ServerAliveCountMax=4')
if ($ShowLogin) {
    & ssh.exe @common $Target 'cat /root/edgepanel-login'
    exit $LASTEXITCODE
}
$entry = & ssh.exe @common $Target 'sed -n "3p" /opt/edgepanel/data/initial-login'
if ($LASTEXITCODE -or $entry -notmatch '^[a-zA-Z0-9_-]+$') {
    throw 'Could not read the panel entry over SSH'
}
Write-Host "http://127.0.0.1:18888/$entry"
Write-Host 'Keep this window open. Ctrl+C stops the tunnel.'
& ssh.exe @common -o ExitOnForwardFailure=yes -N -L 127.0.0.1:18888:127.0.0.1:18888 $Target

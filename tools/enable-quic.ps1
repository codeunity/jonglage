#Requires -RunAsAdministrator
# Only mirror an existing, explicitly selected private TCP rule.
param(
    [Parameter(Mandatory)]
    [ValidateNotNullOrEmpty()]
    [string]$TcpRuleName,

    [Parameter(Mandatory)]
    [ValidatePattern('^(?:10\.\d{1,3}|172\.(?:1[6-9]|2\d|3[01])|192\.168)\.\d{1,3}\.0/24$')]
    [string]$Subnet
)

$ErrorActionPreference = 'Stop'
$network = [ipaddress]::Parse($Subnet.Split('/')[0])
if ("$network/24" -ne $Subnet) {
    throw 'Specify a private IPv4 network in canonical /24 notation.'
}
$program = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\target\release\jonglage.exe')).Path
$rules = @(Get-NetFirewallRule -Name ([WildcardPattern]::Escape($TcpRuleName)))
if ($rules.Count -ne 1 -or $rules[0].Name -ne $TcpRuleName) {
    throw 'Specify the exact name of one existing TCP rule.'
}
$tcp = $rules[0]
$filter = $tcp | Get-NetFirewallPortFilter
$address = @(($tcp | Get-NetFirewallAddressFilter).RemoteAddress)
if ($tcp.Profile -ne 'Private' -or $tcp.Action -ne 'Allow' -or $tcp.Direction -ne 'Inbound' -or
    $tcp.Enabled -ne 'True' -or $filter.Protocol -ne 'TCP' -or
    @($filter.LocalPort).Count -ne 1 -or $filter.LocalPort -ne '4174' -or
    ($tcp | Get-NetFirewallApplicationFilter).Program -ne $program -or
    $address.Count -ne 1 -or $address[0] -notin @($Subnet, "$network/255.255.255.0")) {
    throw 'The TCP rule must allow only this app on the private subnet and port 4174.'
}
$name = 'Jonglage-QUIC-4174'
if (Get-NetFirewallRule -Name $name -ErrorAction SilentlyContinue) {
    throw 'A UDP rule with that name already exists. No changes were made.'
}
New-NetFirewallRule -Name $name -DisplayName 'Jonglage camera tracking (QUIC)' -Program $program `
    -Profile Private -Direction Inbound -Protocol UDP -LocalPort 4174 -RemoteAddress $Subnet `
    -Action Allow -Enabled True -EdgeTraversalPolicy Block | Out-Null

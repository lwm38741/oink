# One-shot Task Scheduler COM call in the current interactive user's context.
$ErrorActionPreference = 'Stop'
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$user = $identity.Name
$name = 'KVM Lite - ' + $user.Split('\')[-1]
$exe = Join-Path ([Environment]::GetFolderPath('ProgramFiles')) 'KVM-Lite\KVM-Lite.exe'
if ($env:KVM_LOGIN_EXE -ne $exe) { exit 3 }
$service = New-Object -ComObject Schedule.Service
$service.Connect()
$folder = $service.GetFolder('\')
$task = $null
try { $task = $folder.GetTask($name) } catch {
    if ($_.Exception.HResult -ne -2147024894) { throw }
}
if ($task) {
    $def = $task.Definition
    if ($def.Actions.Count -ne 1 -or $def.Actions.Item(1).Path -ne $exe -or
        $def.Actions.Item(1).Arguments -ne '--autostart' -or $def.Principal.RunLevel -ne 1 -or
        $def.Principal.LogonType -ne 3 -or $def.Triggers.Count -ne 1 -or $def.Triggers.Item(1).Type -ne 9 -or
        $def.Principal.UserId -notin @($user,$identity.User.Value,$env:USERNAME)) { exit 4 }
}
switch ($env:KVM_LOGIN_OP) {
    'disable' { if ($task) { $folder.DeleteTask($name,0) }; exit 2 }
    'enable' {
        $def = $service.NewTask(0)
        $def.Principal.UserId = $user
        $def.Principal.LogonType = 3
        $def.Principal.RunLevel = 1
        $def.Settings.ExecutionTimeLimit = 'PT0S'
        $def.Settings.DisallowStartIfOnBatteries = $false
        $def.Settings.StopIfGoingOnBatteries = $false
        $trigger = $def.Triggers.Create(9)
        $trigger.UserId = $user
        $action = $def.Actions.Create(0)
        $action.Path = $exe
        $action.Arguments = '--autostart'
        $action.WorkingDirectory = Split-Path $exe
        $task = $folder.RegisterTaskDefinition($name,$def,6,$user,$null,3)
    }
}
if ($task -and $task.Enabled -and $task.Definition.Triggers.Item(1).Enabled) { exit 0 }
exit 2

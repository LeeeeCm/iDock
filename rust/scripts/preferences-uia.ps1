# Observe only the fixture process. Never inspect titles or input in other apps.
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Push-Location "$PSScriptRoot/.."
try {
    $build=& cargo test --release --offline -p idock-ui --lib --no-run --message-format=json
    if ($LASTEXITCODE) {throw 'UI test build failed'}
    $exe=($build | ConvertFrom-Json | Where-Object { $_.target.name -eq 'idock_ui' -and $_.executable }).executable
    if (!$exe) { throw 'Missing UI test' }
    $root=[Windows.Automation.AutomationElement]::RootElement
    $app=Start-Process -FilePath $exe -ArgumentList 'live_preferences','--ignored','--nocapture' -PassThru -NoNewWindow
    $names=@{}
    try {
        $pidFilter=[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ProcessIdProperty,[int]$app.Id)
        $classFilter=[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ClassNameProperty,'iDockPreferencesWindow')
        $filter=[Windows.Automation.AndCondition]::new($pidFilter,$classFilter)
        while (!$app.HasExited) {
            $win=$root.FindFirst([Windows.Automation.TreeScope]::Children,$filter)
            if ($win) {
                try {
                    $controls=$win.FindAll([Windows.Automation.TreeScope]::Children,[Windows.Automation.Condition]::TrueCondition)
                    foreach ($child in $controls) {
                        $info=$child.Current
                        if ($info.ProcessId -ne $app.Id) { continue }
                        $role=$info.ControlType.ProgrammaticName
                        if (!$info.Name -and $role -ne 'ControlType.Edit') {continue}
                        $key=$role
                        if ($role -eq 'ControlType.CheckBox') {
                            $toggle=$child.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)
                            $key+='.'+$toggle.Current.ToggleState
                        }
                        $names[$key]=$true
                    }
                } catch [System.Windows.Automation.ElementNotAvailableException] {
                    # Page transitions replace native child windows.
                }
            }
            Start-Sleep -Milliseconds 60
        }
    } finally { $app.WaitForExit() }
    if ($app.ExitCode) { throw "Preference test exit $($app.ExitCode)" }
    $names.Keys | Sort-Object
    foreach ($required in 'Button','Edit','Slider','CheckBox.On','CheckBox.Off') {
        if (!$names.ContainsKey("ControlType.$required")) { throw "Missing $required" }
    }
} finally { Pop-Location }

# Things in a window by the name that a screen reader says. Without a name, everything that has one.
# One line each: left, top, width, height, whether it is on, its kind, its name.
param([long]$Window, [string]$Name = '')
[Console]::OutputEncoding = [Text.Encoding]::UTF8
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$A = [System.Windows.Automation.AutomationElement]
$root = $A::FromHandle([IntPtr]$Window)
$what = if ($Name) { New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, $Name) } else { [System.Windows.Automation.Condition]::TrueCondition }
$left = 4000
foreach ($e in $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $what)) {
  if ($left-- -le 0) { break }
  try {
    $c = $e.Current
    $r = $c.BoundingRectangle
    if (-not $c.Name -or $r.IsEmpty) { continue }
    $kind = $c.ControlType.ProgrammaticName -replace '^ControlType\.', ''
    "{0}`t{1}`t{2}`t{3}`t{4}`t{5}`t{6}" -f [int]$r.Left, [int]$r.Top, [int]$r.Width, [int]$r.Height, [int]$c.IsEnabled, $kind, ($c.Name -replace '\s+', ' ')
  } catch { }
}

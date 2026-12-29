# Two small windows for app_tests.py: Windows Forms ("Forms test") and WPF ("Wpf test"). They write what they hear as JSON lines to
# the log, and close themselves after 10 minutes. With -Secret the password field of the second one had the keyboard last.
param([string]$Log,[switch]$Secret)
Add-Type -AssemblyName System.Windows.Forms,System.Drawing,PresentationFramework,PresentationCore,WindowsBase
Add-Type -ReferencedAssemblies System.Windows.Forms 'public class QuietForm : System.Windows.Forms.Form { protected override bool ShowWithoutActivation { get { return true; } } }'
$script:Log=$Log
function Note($key,$value=1){ [IO.File]::AppendAllText($script:Log,(ConvertTo-Json @($key,$value) -Compress)+"`n") }

$f=New-Object QuietForm; $f.Text='Forms test'; $f.StartPosition='Manual'; $f.Location='100,100'; $f.Size='420,960'
$y=40
function Put($c,$name){ $c.AccessibleName=$name; $c.Top=$script:y; $c.Left=10; $c.Width=250; $script:y+=45; $f.Controls.Add($c) }
$m=New-Object Windows.Forms.MenuStrip; $i=$m.Items.Add('Refresh'); $i.Add_Click({ Note 'Refresh' }); $f.Controls.Add($m)
$b=New-Object Windows.Forms.Button; $b.Text='Apply'; Put $b 'Apply'; $b.Add_Click({ Note 'Apply' })
$c=New-Object Windows.Forms.CheckBox; $c.Text='Enable cap'; Put $c 'Enable cap'; $c.Add_CheckedChanged({ Note 'Enable cap' $c.Checked })
$t=New-Object Windows.Forms.TrackBar; $t.Minimum=30; $t.Maximum=240; $t.Value=60; Put $t 'Limit'; $t.Add_ValueChanged({ Note 'Limit' $t.Value })
$e=New-Object Windows.Forms.TextBox; Put $e 'User name'; $e.Add_TextChanged({ Note 'User name' $e.Text }); $e.Add_LostFocus({ Note 'User name taken' $e.Text })
$q=New-Object Windows.Forms.ComboBox; $q.DropDownStyle='DropDownList'; [void]$q.Items.AddRange(@('Low','Medium','High')); $q.SelectedIndex=0; Put $q 'Quality'; $q.Add_SelectedIndexChanged({ Note 'Quality' "$($q.SelectedItem)" })
$s=New-Object Windows.Forms.TextBox; $s.UseSystemPasswordChar=$true; Put $s 'Secret'; $s.Add_TextChanged({ Note 'Secret' })
foreach($i in 'Quiet','Loud'){ $r=New-Object Windows.Forms.RadioButton; $r.Text=$i; Put $r $i; $r.Add_CheckedChanged({ param($o) if($o.Checked){ Note 'Radio' $o.Text } }) }
$li=New-Object Windows.Forms.ListBox; $li.Height=40; [void]$li.Items.AddRange(@('Red','Green','Blue')); Put $li 'Color'; $li.Add_SelectedIndexChanged({ Note 'Color' "$($li.SelectedItem)" })
$nu=New-Object Windows.Forms.NumericUpDown; $nu.Maximum=500; $nu.Value=10; Put $nu 'Count'; $nu.Add_ValueChanged({ Note 'Count' ([int]$nu.Value) })
$tc=New-Object Windows.Forms.TabControl; $tc.Height=80; $tc.TabPages.Add('Basic','Basic'); $tc.TabPages.Add('Expert','Expert'); $ho=New-Object Windows.Forms.CheckBox; $ho.Text='Hidden option'; $tc.TabPages[1].Controls.Add($ho); Put $tc 'Pages'; $script:y+=45
$tc.Add_SelectedIndexChanged({ Note 'Page' $tc.SelectedTab.Text }); $ho.Add_CheckedChanged({ Note 'Hidden option' $ho.Checked })
$ask=New-Object Windows.Forms.Button; $ask.Text='Ask'; Put $ask 'Ask'
$ask.Add_Click({ $d=New-Object QuietForm; $d.Text='A question'; $d.Size='300,150'; $ok=New-Object Windows.Forms.Button; $ok.Text='Confirm'; $ok.Add_Click({ Note 'Confirm'; $d.Close() }); $d.Controls.Add($ok); [void]$d.ShowDialog($f) })
$f.Show()

[xml]$x=@'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml" Title="Wpf test" ShowActivated="False" WindowStartupLocation="Manual" Left="700" Top="100" Width="420" Height="460">
 <TabControl><TabItem Header="General"><StackPanel>
  <Button x:Name="b" Content="Apply"/><CheckBox x:Name="c" Content="Enable cap"/>
  <Slider x:Name="s" AutomationProperties.Name="Limit" Minimum="30" Maximum="240" Value="60"/>
  <TextBox x:Name="t" AutomationProperties.Name="User name"/>
  <ComboBox x:Name="q" AutomationProperties.Name="Quality" SelectedIndex="0"><ComboBoxItem Content="Low"/><ComboBoxItem Content="Medium"/><ComboBoxItem Content="High"/></ComboBox>
  <PasswordBox x:Name="p" AutomationProperties.Name="Secret"/>
  <RadioButton Content="Quiet"/><RadioButton x:Name="r" Content="Loud"/>
  <ListBox x:Name="l" AutomationProperties.Name="Color"><ListBoxItem Content="Red"/><ListBoxItem Content="Green"/><ListBoxItem Content="Blue"/></ListBox><Button x:Name="a" Content="Ask in WPF"/></StackPanel></TabItem>
  <TabItem x:Name="tab2" Header="Advanced"><StackPanel><CheckBox x:Name="d" Content="Deep option"/><ToggleButton x:Name="g" Content="Night mode"/><TextBox x:Name="h" AutomationProperties.Name="Night mode from"/></StackPanel></TabItem></TabControl></Window>
'@
$w=[Windows.Markup.XamlReader]::Load((New-Object System.Xml.XmlNodeReader $x)); $n={ param($k) $w.FindName($k) }
(& $n b).Add_Click({ Note 'wpf Apply' }); (& $n c).Add_Checked({ Note 'wpf Enable cap' $true }); (& $n s).Add_ValueChanged({ param($o) Note 'wpf Limit' $o.Value })
(& $n t).Add_TextChanged({ param($o) Note 'wpf User name' $o.Text }); (& $n q).Add_SelectionChanged({ param($o) Note 'wpf Quality' $o.SelectedItem.Content })
(& $n p).Add_PasswordChanged({ Note 'wpf Secret' }); (& $n d).Add_Checked({ Note 'wpf Deep option' $true }); (& $n g).Add_Checked({ Note 'wpf Night mode' $true }); (& $n h).Add_TextChanged({ param($o) Note 'wpf Night from' $o.Text })
(& $n r).Add_Checked({ Note 'wpf Radio' 'Loud' }); (& $n l).Add_SelectionChanged({ param($o) Note 'wpf Color' $o.SelectedItem.Content })
(& $n a).Add_Click({ $d=New-Object Windows.Window; $d.Title='A small dialog'; $d.Width=300; $d.Height=150; $d.ShowActivated=$false; $d.Owner=$w
  $i=New-Object Windows.Controls.TextBox; [Windows.Automation.AutomationProperties]::SetName($i,'Answer'); $i.Add_TextChanged({ param($o) Note 'wpf Answer' $o.Text }); $d.Content=$i; [void]$i.Focus(); [void]$d.ShowDialog() })
$w.Show(); if($Secret){ [void]$w.Activate(); [void](& $n p).Focus(); $f.Activate() }

# reads the number field as an app does when the user presses OK
$rd=New-Object Windows.Threading.DispatcherTimer; $rd.Interval=[TimeSpan]::FromSeconds(1); $rd.Add_Tick({ [void]$nu.Value }); $rd.Start()
$stop=New-Object Windows.Threading.DispatcherTimer; $stop.Interval=[TimeSpan]::FromMinutes(10); $stop.Add_Tick({ [Windows.Threading.Dispatcher]::CurrentDispatcher.InvokeShutdown() }); $stop.Start()
[void]$w.Dispatcher.BeginInvoke([Windows.Threading.DispatcherPriority]::ApplicationIdle,[Action]{ Note 'ready' })
[Windows.Threading.Dispatcher]::Run()

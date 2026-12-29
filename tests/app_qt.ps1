# A window for app_tests.py that says to UI Automation that it is made with Qt ("Qt test"): its field gets the focus only after some
# presses of the Tab key. After the 4th one the user is there: the window then shares the keyboard of the thread USER, as two
# windows of one program do. With -Focus the field has the focus from the start, with -Editor
# another one that keeps it, as a field of several lines does with the Tab key. It writes what it hears as JSON lines to the log, and closes itself after 1 minute.
param([string]$Log,[uint32]$User,[switch]$Focus,[switch]$Editor)
Add-Type -ReferencedAssemblies System.Windows.Forms,System.Drawing,UIAutomationProvider,UIAutomationTypes,WindowsBase @'
using System; using System.IO; using System.Runtime.InteropServices; using System.Windows.Automation; using System.Windows.Automation.Provider; using System.Windows.Forms;
public class QtForm : Form, IRawElementProviderFragmentRoot {
  [DllImport("user32.dll")] static extern bool AttachThreadInput(uint a, uint b, bool on);
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  public string Log; public uint User; public int Tabs; public bool Editor; public Field field, notes;
  public QtForm() { Text = "Qt test"; StartPosition = FormStartPosition.Manual; SetBounds(100, 100, 500, 300); field = new Field(this, "Path", 1); notes = new Field(this, "Notes", 2); }
  protected override bool ShowWithoutActivation { get { return true; } }
  public void Note(string what, object value) { File.AppendAllText(Log, "[\"" + what + "\", " + value + "]\n"); }
  public override bool PreProcessMessage(ref Message m) { return false; }
  protected override void WndProc(ref Message m) {
    if (m.Msg == 0x3D && (int)(long)m.LParam == AutomationInteropProvider.RootObjectId) { m.Result = AutomationInteropProvider.ReturnRawElementProvider(Handle, m.WParam, m.LParam, this); return; }
    if (m.Msg == 0x100 && (int)m.WParam == 9) { Tabs++; Note("tabs", Tabs); if (Tabs == 4) { AttachThreadInput(GetCurrentThreadId(), User, true); Note("arrived", 1); } }
    if (m.Msg == 0x8) Note("WM_KILLFOCUS", Tabs);
    base.WndProc(ref m);
  }
  public ProviderOptions ProviderOptions { get { return ProviderOptions.ServerSideProvider; } }
  public IRawElementProviderSimple HostRawElementProvider { get { return AutomationInteropProvider.HostProviderFromHandle(Handle); } }
  public object GetPatternProvider(int id) { return null; }
  public object GetPropertyValue(int id) { return null; }
  public System.Windows.Rect BoundingRectangle { get { return System.Windows.Rect.Empty; } }
  public IRawElementProviderFragmentRoot FragmentRoot { get { return this; } }
  public IRawElementProviderSimple[] GetEmbeddedFragmentRoots() { return null; }
  public int[] GetRuntimeId() { return null; }
  public IRawElementProviderFragment Navigate(NavigateDirection d) { return d == NavigateDirection.FirstChild ? field : d == NavigateDirection.LastChild ? (Editor ? notes : field) : null; }
  public void SetFocus() { }
  public IRawElementProviderFragment ElementProviderFromPoint(double x, double y) { return field; }
  public IRawElementProviderFragment GetFocus() { return null; }
}
public class Field : IRawElementProviderFragment, IValueProvider {
  QtForm form; string text = "", name; int id;
  public Field(QtForm f, string n, int i) { form = f; name = n; id = i; }
  public ProviderOptions ProviderOptions { get { return ProviderOptions.ServerSideProvider; } }
  public IRawElementProviderSimple HostRawElementProvider { get { return null; } }
  public object GetPatternProvider(int id) { return id == ValuePatternIdentifiers.Pattern.Id ? this : null; }
  public object GetPropertyValue(int property) {
    if (property == AutomationElementIdentifiers.NameProperty.Id) return name;
    if (property == AutomationElementIdentifiers.FrameworkIdProperty.Id) return "Qt";
    if (property == AutomationElementIdentifiers.ControlTypeProperty.Id) return ControlType.Edit.Id;
    if (property == AutomationElementIdentifiers.IsPasswordProperty.Id) return false;
    if (property == AutomationElementIdentifiers.IsEnabledProperty.Id || property == AutomationElementIdentifiers.IsKeyboardFocusableProperty.Id || property == AutomationElementIdentifiers.IsControlElementProperty.Id || property == AutomationElementIdentifiers.IsContentElementProperty.Id) return true;
    if (property == AutomationElementIdentifiers.HasKeyboardFocusProperty.Id) return form.Editor ? id == 2 : form.Tabs >= 12;
    return null;
  }
  public System.Windows.Rect BoundingRectangle { get { return new System.Windows.Rect(form.Left + 20, form.Top + 60, 200, 30); } }
  public IRawElementProviderFragmentRoot FragmentRoot { get { return form; } }
  public IRawElementProviderSimple[] GetEmbeddedFragmentRoots() { return null; }
  public int[] GetRuntimeId() { return new int[] { AutomationInteropProvider.AppendRuntimeId, id }; }
  public IRawElementProviderFragment Navigate(NavigateDirection d) {
    if (d == NavigateDirection.Parent) return form;
    return !form.Editor ? null : d == NavigateDirection.NextSibling && id == 1 ? form.notes : d == NavigateDirection.PreviousSibling && id == 2 ? form.field : null;
  }
  public void SetFocus() { }
  public bool IsReadOnly { get { return false; } }
  public string Value { get { return text; } }
  public void SetValue(string value) { text = value; form.Note(name, "\"" + value + "\""); }
}
'@
$f=New-Object QtForm; $f.Log=$Log; $f.User=$User; $f.Editor=$Editor; if($Focus){ $f.Tabs=12 }; $f.Show(); $f.Note('ready',$f.Handle.ToInt64())
$t=New-Object Windows.Forms.Timer; $t.Interval=60000; $t.Add_Tick({ $f.Close() }); $t.Start(); [Windows.Forms.Application]::Run($f)

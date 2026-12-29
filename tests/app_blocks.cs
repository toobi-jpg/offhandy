// A window for app_tests.py whose button "New Image" opens a modal dialog inside the call of Invoke, as programs made with Qt do: the call comes
// back only when the dialog has closed. Provider calls come to the thread of the window, and the dialog pumps messages there. A second window of
// the same thread stays beside it. The entries of its menu "Tools" close the menu and then work for 5 s, "Load" after it has
// shown a window. It writes what it hears as JSON lines to the log, and closes itself after 5 minutes.
//   app_blocks.exe LOG blocks [plain] [silent] [reminder] [slow] [busy] [popup] [tools]     plain: only UI Automation gets an answer, not the older interface for screen readers
//   silent: Invoke opens no window and just never comes back, but the window goes on
//   slow: UI Automation asks each window twice and waits 0.35 s each time, and Invoke opens a window that is no modal dialog, and comes back 0.9 s later
//   busy: the program works in pieces of 0.25 s, and answers between them
//   reminder: 1 s after the click a window opens that belongs to no other one
//   popup: Invoke opens a menu in place of the dialog. As with Qt it belongs to no window, and the window behind it stays in use
//   tools: the second window belongs to the first one, and its button opens a dialog that belongs to the first one too. Both windows stay in use
using System; using System.Drawing; using System.IO; using System.Runtime.InteropServices; using System.Threading;
using System.Windows.Automation; using System.Windows.Automation.Provider; using System.Windows.Forms;
using Id = System.Windows.Automation.AutomationElementIdentifiers;

class App {
  static string log; public static bool Silent, Plain, Reminder, Slow, Popup, Tools;
  static readonly DateTime Epoch = new DateTime(1970, 1, 1);
  public static void Note(string what, object value) { File.AppendAllText(log, "[\"" + what + "\", " + value + "]\n"); }
  public static long Now { get { return (long)(DateTime.UtcNow - Epoch).TotalMilliseconds; } }
  [STAThread] static void Main(string[] args) {
    log = args[0]; Plain = Array.IndexOf(args, "plain") > 0; Silent = Array.IndexOf(args, "silent") > 0; Reminder = Array.IndexOf(args, "reminder") > 0; Slow = Array.IndexOf(args, "slow") > 0; Popup = Array.IndexOf(args, "popup") > 0; Tools = Array.IndexOf(args, "tools") > 0;
    var tools = new Window("Blocks tools", new Rectangle(700, 100, 300, 200), "Brush"); tools.Show();
    var main = new Window("Blocks test", new Rectangle(100, 100, 500, 300), "New Image", "Save", "Count", "Tools"); main.Show(); if (Tools) tools.Owner = main;
    var end = new System.Windows.Forms.Timer { Interval = 300000 }; end.Tick += delegate { Environment.Exit(0); }; end.Start();
    if (Array.IndexOf(args, "busy") > 0) { var work = new System.Windows.Forms.Timer { Interval = 1 }; work.Tick += delegate { Thread.Sleep(250); }; work.Start(); }
    main.FormClosed += delegate { Environment.Exit(0); };
    Note("ready", main.Handle.ToInt64()); Application.Run();
  }
}

[ComVisible(true)] public class Window : Form, IRawElementProviderFragmentRoot {
  public readonly Button[] Buttons; readonly Root root;
  public Window(string title, Rectangle place, params string[] names) {
    Text = title; StartPosition = FormStartPosition.Manual; Bounds = place; Buttons = new Button[names.Length]; root = new Root(this);
    for (int i = 0; i < names.Length; i++) Buttons[i] = new Button(this, names[i], i);
  }
  protected override bool ShowWithoutActivation { get { return true; } }
  protected override void OnPaint(PaintEventArgs e) {
    foreach (var b in Buttons) { e.Graphics.DrawRectangle(Pens.Black, b.Place); e.Graphics.DrawString(b.Shown, new Font("Segoe UI", 14), Brushes.Black, b.Place.X + 8, b.Place.Y + 6); }
  }
  protected override void OnMouseUp(MouseEventArgs e) { foreach (var b in Buttons) if (b.Place.Contains(e.Location)) { b.Use(); return; } }
  protected override void WndProc(ref Message m) {
    if (App.Slow && m.Msg == 0x3D && (int)(long)m.LParam == AutomationInteropProvider.RootObjectId) Thread.Sleep(350);
    if (m.Msg == 0x3D && ((int)(long)m.LParam == AutomationInteropProvider.RootObjectId || (int)(long)m.LParam == -4 && !App.Plain)) // Qt gives its provider also to the older interface (OBJID_CLIENT)
      { m.Result = AutomationInteropProvider.ReturnRawElementProvider(Handle, m.WParam, m.LParam, root); return; }
    base.WndProc(ref m);
  }
  // the root is an object of its own, because a form cannot be marshalled to its thread
  public ProviderOptions ProviderOptions { get { return root.ProviderOptions; } }
  public IRawElementProviderSimple HostRawElementProvider { get { return root.HostRawElementProvider; } }
  public object GetPatternProvider(int id) { return null; }
  public object GetPropertyValue(int id) { return null; }
  public System.Windows.Rect BoundingRectangle { get { return System.Windows.Rect.Empty; } }
  public IRawElementProviderFragmentRoot FragmentRoot { get { return root; } }
  public IRawElementProviderSimple[] GetEmbeddedFragmentRoots() { return null; }
  public int[] GetRuntimeId() { return null; }
  public IRawElementProviderFragment Navigate(NavigateDirection d) { return null; }
  void IRawElementProviderFragment.SetFocus() { }
  public IRawElementProviderFragment ElementProviderFromPoint(double x, double y) { return root; }
  IRawElementProviderFragment IRawElementProviderFragmentRoot.GetFocus() { return null; }
  public Root TheRoot { get { return root; } }
}

/// StandardOleMarshalObject and UseComThreading: the calls come to the thread of the window, as those of Qt do.
[ComVisible(true)] public class Root : StandardOleMarshalObject, IRawElementProviderFragmentRoot {
  readonly Window w; readonly IntPtr handle;
  public Root(Window window) { w = window; handle = window.Handle; }
  public ProviderOptions ProviderOptions { get { return ProviderOptions.ServerSideProvider | ProviderOptions.UseComThreading; } }
  public IRawElementProviderSimple HostRawElementProvider { get { return AutomationInteropProvider.HostProviderFromHandle(handle); } }
  public object GetPatternProvider(int id) { return null; }
  public object GetPropertyValue(int id) { return id == Id.FrameworkIdProperty.Id ? "Qt" : null; }
  public System.Windows.Rect BoundingRectangle { get { return System.Windows.Rect.Empty; } }
  public IRawElementProviderFragmentRoot FragmentRoot { get { return this; } }
  public IRawElementProviderSimple[] GetEmbeddedFragmentRoots() { return null; }
  public int[] GetRuntimeId() { return null; }
  public IRawElementProviderFragment Navigate(NavigateDirection d) { return d == NavigateDirection.FirstChild ? w.Buttons[0] : d == NavigateDirection.LastChild ? w.Buttons[w.Buttons.Length - 1] : null; }
  public void SetFocus() { }
  public IRawElementProviderFragment ElementProviderFromPoint(double x, double y) {
    var at = w.PointToClient(new Point((int)x, (int)y)); foreach (var b in w.Buttons) if (b.Place.Contains(at)) return b; return this;
  }
  public IRawElementProviderFragment GetFocus() { return null; }
}

[ComVisible(true)] public class Button : StandardOleMarshalObject, IRawElementProviderFragment, IInvokeProvider, IExpandCollapseProvider {
  static int count; Window menu; readonly Window w; readonly int id; public readonly string Name;
  public Button(Window window, string name, int i) { w = window; Name = name; id = i; }
  public string Shown { get { return Name == "Count" ? "Count " + count : Name; } }
  public Rectangle Place { get { return new Rectangle(20, 20 + 60 * id, 180, 40); } }
  public ProviderOptions ProviderOptions { get { return w.TheRoot.ProviderOptions; } }
  public IRawElementProviderSimple HostRawElementProvider { get { return null; } }
  public object GetPatternProvider(int pattern) { return pattern == (Name == "Tools" ? ExpandCollapsePatternIdentifiers.Pattern.Id : InvokePatternIdentifiers.Pattern.Id) ? this : null; }
  public void Expand() { menu = new Window("", new Rectangle(150, 300, 300, 180), "Slow entry", "Load"); menu.Show(); }
  public void Collapse() { if (menu != null) menu.Close(); }
  public ExpandCollapseState ExpandCollapseState { get { return menu != null && menu.Visible ? ExpandCollapseState.Expanded : ExpandCollapseState.Collapsed; } }
  public object GetPropertyValue(int p) {
    if (p == Id.NameProperty.Id) return Shown;
    if (p == Id.FrameworkIdProperty.Id) return "Qt";
    if (p == Id.ControlTypeProperty.Id) return (Name == "Tools" || Name == "Slow entry" || Name == "Load" ? ControlType.MenuItem : ControlType.Button).Id;
    if (p == Id.IsPasswordProperty.Id || p == Id.IsOffscreenProperty.Id) return false;
    if (p == Id.IsEnabledProperty.Id || p == Id.IsControlElementProperty.Id || p == Id.IsContentElementProperty.Id) return true;
    return null;
  }
  public System.Windows.Rect BoundingRectangle { get { var r = w.RectangleToScreen(Place); return new System.Windows.Rect(r.X, r.Y, r.Width, r.Height); } }
  public IRawElementProviderFragmentRoot FragmentRoot { get { return w.TheRoot; } }
  public IRawElementProviderSimple[] GetEmbeddedFragmentRoots() { return null; }
  public int[] GetRuntimeId() { return new int[] { AutomationInteropProvider.AppendRuntimeId, id + 1 }; }
  public IRawElementProviderFragment Navigate(NavigateDirection d) {
    int to = d == NavigateDirection.NextSibling ? id + 1 : d == NavigateDirection.PreviousSibling ? id - 1 : -1;
    return d == NavigateDirection.Parent ? (IRawElementProviderFragment)w.TheRoot : to >= 0 && to < w.Buttons.Length ? w.Buttons[to] : null;
  }
  public void SetFocus() { }
  public void Invoke() { App.Note("invoke", "\"" + Name + "\""); Use(); App.Note("invoke done", 1); }
  public void Use() {
    if (Name == "Count") { count++; App.Note("count", count); w.Invalidate(); return; }
    if (Name == "Cancel" || Name == "Create") { App.Note("closed by", "\"" + Name + "\""); w.Close(); return; }
    if (Name == "Slow entry") { w.Close(); Thread.Sleep(5000); return; }
    if (Name == "Load") { w.Hide(); new Window("Loaded", new Rectangle(600, 400, 260, 120), "Dismiss").Show(); Thread.Sleep(5000); return; } // Windows Forms hides its menus
    if (Name == "Brush" && App.Tools) { var dialog = new Window("Brush options", new Rectangle(200, 200, 360, 240), "Create", "Cancel"); dialog.Show(w.Owner); while (dialog.Visible) { Application.DoEvents(); Thread.Sleep(5); } return; }
    if (Name != "New Image") return;
    if (App.Reminder) { var soon = new System.Windows.Forms.Timer { Interval = 1000 }; soon.Tick += delegate { soon.Stop(); new Window("Reminder", new Rectangle(600, 400, 260, 120), "Dismiss").Show(); }; soon.Start(); }
    if (App.Slow) new Window("Options", new Rectangle(200, 200, 360, 240), "Create", "Cancel").Show(w);
    if (App.Silent || App.Slow) { var until = App.Now + (App.Slow ? 900 : 240000); while (App.Now < until) { Application.DoEvents(); Thread.Sleep(5); } return; }
    if (App.Popup) { var menu = new Window("", new Rectangle(120, 160, 260, 120), "Portrait") { FormBorderStyle = FormBorderStyle.None }; menu.Show(); while (menu.Visible) { Application.DoEvents(); Thread.Sleep(5); } return; }
    using (var dialog = new Window("New document", new Rectangle(200, 200, 360, 240), "Create", "Cancel")) dialog.ShowDialog(w);
  }
}

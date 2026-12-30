// Two windows for app_tests.py, made with the C# compiler of Windows: "Net forms" (Windows Forms) and "Net wpf" (WPF), with what programs have
// beside single controls: menus, tables, trees, a date and an area that the program draws itself. What they hear goes to LOG as JSON lines.
//   app_net.exe LOG forms|wpf [old]     old: with the accessibility that programs made before 2017 have
//   app_net.exe LOG wpf late|astray|pages [slow]     the list of towns on a bad day, see Towns; slow: it needs 0.4 s for each page
//   app_net.exe LOG wpf pages short     its list has 120 towns: a look through all 500 takes about as long as a step may look
//   app_net.exe LOG wpf pages stuck     no look comes to its third page, see StuckScroll; a short list "Copies" is below it
//   app_net.exe LOG wpf pages silent     after the first look at the window it does not answer for 4.6 s
//   app_net.exe LOG wpf small     only the list of towns and the buttons
//   app_net.exe LOG wpf small seat     and its last row begins with the name of a kind
//   app_net.exe LOG wpf small built     and a list "Invoices" that has made all its rows, see Invoice
//   app_net.exe LOG wpf small unready     with controls that cannot be used yet at the first question, see Unready
//   app_net.exe LOG wpf small pad     with a number pad: one key has a word for its digit as its name, as those of Calculator
//   app_net.exe LOG wpf titled     the windows of its menus have a title, as those of WinUI, and a disabled button has the name of an entry
//   app_net.exe LOG wpf busy     it needs 2.5 s until a context menu opens
//   app_net.exe LOG forms gone     it closes its list of files when a look at the window comes to the end, see Last
//   app_net.exe LOG drags [clock]     "Net drags": areas and a button that take a drag for something else, see DragsWindow; clock: with a clock
//   app_net.exe LOG sheet [quiet|letter [clock]|open|lost [secret|signs|valued]]     "Net sheet": it draws all its controls itself, as some office programs do, see SheetWindow
//   app_net.exe LOG forms save|open|now-save|now-open FILE     with a dialog of Windows in which FILE is chosen: the older one, which
//                                                                also opens on a hidden desktop, or the one of today
using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Runtime.Versioning;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using System.Windows.Automation.Provider;
using System.Windows.Threading;
using W = System.Windows;
using C = System.Windows.Controls;
using P = System.Windows.Automation.Peers;

[assembly: AssemblyTitle("Harbour planner"), AssemblyProduct("Quay tools")]
[assembly: TargetFramework(".NETFramework,Version=v4.8")]

static class Net
{
    static string log;

    public static void Note(string key, object value) { File.AppendAllText(log, new JavaScriptSerializer().Serialize(new[] { key, value }) + "\n"); }

    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr context);

    [STAThread]
    static void Main(string[] args)
    {
        log = args[0];
        if (args.Contains("old")) foreach (var level in new[] { "", ".2", ".3", ".4" }) AppContext.SetSwitch("Switch.UseLegacyAccessibilityFeatures" + level, true);
        if (!args.Contains("unaware")) SetProcessDpiAwarenessContext((IntPtr)(-4));
        Towns.Day = new[] { "late", "astray", "pages" }.FirstOrDefault(args.Contains) ?? "";
        new System.Threading.Timer(_ => Environment.Exit(0), null, 600000, -1);
        if (args[1] == "forms") Application.EnableVisualStyles(); // without it a tree gives all its entries its own name
        if (args[1] == "forms") Application.Run(new FormsWindow(args.Contains("gone"), args.Length > 3 ? args[2] : "", args.Last()));
        else if (args[1] == "drags") Application.Run(new DragsWindow(args.Contains("clock")));
        else if (args[1] == "sheet") Application.Run(new SheetWindow(args));
        else
        {
            var app = new W.Application();
            var window = new WpfWindow();
            if (args.Contains("dialog"))
            {
                var above = new W.Window { Title = "Net owner", ShowActivated = false, Left = 40, Top = 40, Width = 300, Height = 200 };
                above.Show();
                window.Owner = above;
                var asks = new W.Window { Title = "Net question", ShowActivated = false, Left = 200, Top = 200, Width = 300, Height = 200, Content = new C.Button { Content = "Yes or no" } };
                window.ContentRendered += (s, e) => { asks.Owner = window; asks.Show(); };
            }
            app.Run(window);
        }
    }
}

class Drawing : Panel
{
    static readonly Rectangle carried = new Rectangle(100, 10, 60, 30);
    Rectangle thing = new Rectangle(20, 60, 60, 30);
    bool marked, held, carries;
    Point grip;
    int moves;

    public Drawing()
    {
        DoubleBuffered = AllowDrop = true;
        DragOver += (s, e) => e.Effect = DragDropEffects.Move;
        DragDrop += (s, e) => Net.Note("dropped", 1);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        e.Graphics.FillRectangle(marked ? Brushes.IndianRed : Brushes.PaleGreen, 20, 10, 60, 30);
        e.Graphics.FillRectangle(Brushes.Orange, carried);
        e.Graphics.FillRectangle(Brushes.RoyalBlue, thing);
        e.Graphics.DrawRectangle(Pens.Black, 0, 0, Width - 1, Height - 1);
    }

    protected override void OnMouseDown(MouseEventArgs e)
    {
        Net.Note("down", e.X + "," + e.Y);
        held = thing.Contains(e.Location);
        carries = carried.Contains(e.Location);
        grip = new Point(e.X - thing.X, e.Y - thing.Y);
        if (new Rectangle(20, 10, 60, 30).Contains(e.Location)) { marked = !marked; Invalidate(); }
    }

    protected override void OnMouseMove(MouseEventArgs e)
    {
        if (carries)
        {
            carries = false;
            Net.Note("carry", DoDragDrop("a text", DragDropEffects.All).ToString());
        }
        if (!held) return;
        moves++;
        thing.Location = new Point(e.X - grip.X, e.Y - grip.Y);
        Invalidate();
    }

    protected override void OnMouseUp(MouseEventArgs e)
    {
        if (held) Net.Note("thing", thing.X + "," + thing.Y);
        if (held) Net.Note("moves", moves);
        Net.Note("up", e.X + "," + e.Y);
        held = carries = false;
    }
}

// The thing under the mouse gets another colour. A drag does nothing.
class Lights : Panel
{
    static readonly Rectangle[] things = { new Rectangle(10, 20, 80, 60), new Rectangle(190, 20, 80, 60) };
    Point mouse = new Point(-1, -1);

    public Lights() { DoubleBuffered = true; }

    protected override void OnPaint(PaintEventArgs e) { foreach (var thing in things) e.Graphics.FillRectangle(thing.Contains(mouse) ? Brushes.Orange : Brushes.RoyalBlue, thing); }

    protected override void OnMouseMove(MouseEventArgs e) { mouse = e.Location; Invalidate(); }
}

// It is so slow after a press that a drag from it is broken off.
class SlowButton : Button
{
    bool held;

    protected override void OnMouseDown(MouseEventArgs e) { held = true; base.OnMouseDown(e); }

    protected override void OnMouseMove(MouseEventArgs e)
    {
        if (held) System.Threading.Thread.Sleep(2700);
        held = false;
        base.OnMouseMove(e);
    }
}

// So slow at the first move that the drag is broken off, and with the next one it begins a drag and drop of Windows.
class LateCarrier : Panel
{
    int moves = -1;

    public LateCarrier()
    {
        AllowDrop = true;
        DragOver += (s, e) => e.Effect = DragDropEffects.Move;
        DragDrop += (s, e) => Net.Note("dropped", 1);
        MouseDown += (s, e) => moves = 0;
        MouseMove += (s, e) =>
        {
            if (moves < 0) return;
            if (moves++ == 0) { System.Threading.Thread.Sleep(2700); return; }
            moves = -1;
            Net.Note("carry", DoDragDrop("a text", DragDropEffects.All).ToString());
        };
    }
}

// It says that it is a button, but not how to press it, and shows no text.
class Mute : Control, IRawElementProviderSimple
{
    public Mute() { BackColor = Color.RoyalBlue; }

    protected override void WndProc(ref Message m)
    {
        if (m.Msg != 0x3D || (int)(long)m.LParam != -25) base.WndProc(ref m); // WM_GETOBJECT, UiaRootObjectId
        else m.Result = AutomationInteropProvider.ReturnRawElementProvider(Handle, m.WParam, m.LParam, this);
    }

    public ProviderOptions ProviderOptions { get { return ProviderOptions.ServerSideProvider; } }

    public IRawElementProviderSimple HostRawElementProvider { get { return AutomationInteropProvider.HostProviderFromHandle(Handle); } }

    public object GetPatternProvider(int pattern) { return null; }

    public object GetPropertyValue(int property)
    {
        if (property == 30003) return 50000; // the type: a button
        return property == 30005 ? AccessibleName : null;
    }
}

class DragsWindow : Form
{
    protected override bool ShowWithoutActivation { get { return true; } }

    public DragsWindow(bool clock)
    {
        Text = "Net drags";
        StartPosition = FormStartPosition.Manual;
        Bounds = new Rectangle(60, 60, 600, 400);
        Controls.Add(new Lights { Bounds = new Rectangle(10, 10, 280, 100) });
        var delete = new SlowButton { Text = "Delete all", Bounds = new Rectangle(10, 130, 120, 40) };
        delete.Click += (s, e) => Net.Note("deleted", 1);
        Controls.Add(delete);
        var asks = new Panel { Bounds = new Rectangle(10, 190, 280, 100), BackColor = Color.Beige };
        asks.MouseUp += (s, e) => { Net.Note("asked", 1); BeginInvoke((Action)(() => MessageBox.Show(this, "This cannot be moved"))); };
        Controls.Add(asks);
        Controls.Add(new LateCarrier { Bounds = new Rectangle(10, 300, 280, 50), BackColor = Color.Orange });
        foreach (var name in new[] { "Mixer", "Frozen" })
        {
            var mute = new Mute { AccessibleName = name, Enabled = name == "Mixer", Bounds = new Rectangle(name == "Mixer" ? 320 : 430, 310, 90, 40) };
            mute.MouseUp += (s, e) => { mute.BackColor = Color.Orange; Net.Note("mute", name); };
            Controls.Add(mute);
        }
        // its entries have no text, so they have no name
        var drawn = new ListBox { DrawMode = DrawMode.OwnerDrawFixed, ItemHeight = 30, Bounds = new Rectangle(320, 130, 200, 160) };
        drawn.Items.AddRange(new object[] { "", "", "" });
        drawn.DrawItem += (s, e) => e.Graphics.FillRectangle(Brushes.PaleGreen, e.Bounds);
        drawn.MouseDown += (s, e) => Net.Note("drawn", 1);
        Controls.Add(drawn);
        var time = new Label { Text = "0", Font = new Font(Font.FontFamily, 24), Bounds = new Rectangle(420, 10, 120, 50) };
        Controls.Add(time);
        var ticks = new Timer { Interval = 1000, Enabled = clock };
        ticks.Tick += (s, e) => time.Text = DateTime.Now.Second.ToString();
        Shown += (s, e) => Net.Note("ready", Handle.ToInt64());
    }
}

// A control that is no window, only a drawing in one. It can be pressed by UI Automation, but Offhandy cannot know that this goes without the
// mouse of the user.
class Part : IRawElementProviderFragment, IInvokeProvider, IToggleProvider, IExpandCollapseProvider, IValueProvider
{
    public const int Button = 50000, CheckBox = 50002, MenuItem = 50011, Custom = 50025, Table = 50036, Edit = 50004;
    static int parts;
    readonly int id = ++parts;
    public DrawsItself Of;
    public string Name;
    public int Kind = Button;
    public Rectangle Place;
    public Action Press = () => { };
    public bool NewId; // at each look
    public Func<string> Shows; // the value of a cell that has one

    public ProviderOptions ProviderOptions { get { return ProviderOptions.ServerSideProvider | ProviderOptions.UseComThreading; } }
    public IRawElementProviderSimple HostRawElementProvider { get { return null; } }
    public IRawElementProviderFragmentRoot FragmentRoot { get { return Of; } }
    public W.Rect BoundingRectangle { get { var r = Of.RectangleToScreen(Place); return new W.Rect(r.X, r.Y, r.Width, r.Height); } }
    public int[] GetRuntimeId() { return new[] { AutomationInteropProvider.AppendRuntimeId, NewId ? ++parts : id }; }
    public IRawElementProviderSimple[] GetEmbeddedFragmentRoots() { return null; }
    public void SetFocus() { Net.Note("focus asked", Name); }

    public IRawElementProviderFragment Navigate(NavigateDirection way)
    {
        if (way == NavigateDirection.Parent) return Of;
        var next = way == NavigateDirection.NextSibling ? 1 : way == NavigateDirection.PreviousSibling ? -1 : 0;
        return next == 0 ? null : Of.Parts.ElementAtOrDefault(Of.Parts.IndexOf(this) + next);
    }

    public object GetPatternProvider(int pattern)
    {
        return pattern == 10000 && Kind == Button || pattern == 10015 && Kind == CheckBox || pattern == 10005 && Kind == MenuItem || pattern == 10002 && Shows != null ? this : null;
    }

    public object GetPropertyValue(int property)
    {
        switch (property)
        {
            case 30003: return Kind;
            case 30005: return Name;
            case 30008: return Of.Active == Name; // also in the copy that the window behind a question has
            case 30009: return true;
            case 30010: return true;
            case 30019: return Kind == Edit; // IsPassword
            default: return null;
        }
    }

    public void Invoke() { Net.Note("pressed by UI Automation", Name); }
    public void Toggle() { Invoke(); }
    public void Expand() { Invoke(); }
    public void Collapse() { }
    public bool IsReadOnly { get { return false; } }
    public string Value { get { return Shows(); } }
    public void SetValue(string value) { Invoke(); }
    public W.Automation.ToggleState ToggleState { get { return W.Automation.ToggleState.Off; } }
    public W.Automation.ExpandCollapseState ExpandCollapseState { get { return W.Automation.ExpandCollapseState.Collapsed; } }
}

class DrawsItself : Form, IRawElementProviderFragmentRoot
{
    public List<Part> Parts = new List<Part>();
    public string Active = "";

    public DrawsItself() { DoubleBuffered = true; }

    protected void Add(Part part) { part.Of = this; Parts.Add(part); }

    // A click on a control goes to its place, and a key to the one with the focus.
    protected override void OnMouseUp(MouseEventArgs e)
    {
        var hit = Parts.FirstOrDefault(part => part.Kind != Part.Custom && part.Kind != Part.Table && part.Place.Contains(e.Location));
        if (hit == null) { ClickedAt(e.Location); return; }
        Net.Note("clicked", hit.Name);
        hit.Press();
    }

    protected virtual void ClickedAt(Point at) { }

    protected override void OnPaint(PaintEventArgs e)
    {
        foreach (var part in Parts.Where(part => part.Kind != Part.Custom && part.Kind != Part.Table)) e.Graphics.FillRectangle(Brushes.SteelBlue, part.Place);
    }

    protected override void WndProc(ref Message m)
    {
        if (m.Msg != 0x3D || (int)(long)m.LParam != -25) base.WndProc(ref m); // WM_GETOBJECT, UiaRootObjectId
        else m.Result = AutomationInteropProvider.ReturnRawElementProvider(Handle, m.WParam, m.LParam, this);
    }

    public ProviderOptions ProviderOptions { get { return ProviderOptions.ServerSideProvider | ProviderOptions.UseComThreading; } }
    public IRawElementProviderSimple HostRawElementProvider { get { return AutomationInteropProvider.HostProviderFromHandle(Handle); } }
    public IRawElementProviderFragmentRoot FragmentRoot { get { return this; } }
    public W.Rect BoundingRectangle { get { return W.Rect.Empty; } } // the window itself says it
    public int[] GetRuntimeId() { return null; }
    public IRawElementProviderSimple[] GetEmbeddedFragmentRoots() { return null; }
    public void SetFocus() { }
    public object GetPatternProvider(int pattern) { return null; }
    public object GetPropertyValue(int property) { return null; }
    public IRawElementProviderFragment GetFocus() { return Parts.FirstOrDefault(part => part.Name == Active); }

    public IRawElementProviderFragment ElementProviderFromPoint(double x, double y)
    {
        return (IRawElementProviderFragment)Parts.FirstOrDefault(part => part.BoundingRectangle.Contains(x, y)) ?? this;
    }

    public IRawElementProviderFragment Navigate(NavigateDirection way)
    {
        return way == NavigateDirection.FirstChild ? Parts.FirstOrDefault() : way == NavigateDirection.LastChild ? Parts.LastOrDefault() : null;
    }
}

// The question of the sheet has no title. Two of its buttons have the same name, and all of them get another id at each look.
class QuestionWindow : DrawsItself
{
    public QuestionWindow()
    {
        StartPosition = FormStartPosition.Manual;
        Bounds = new Rectangle(200, 200, 360, 160);
        ShowInTaskbar = false;
        var x = 20;
        foreach (var name in new[] { "Keep old format", "Take new format" })
        {
            var answer = name;
            Add(new Part { Name = name, NewId = true, Place = new Rectangle(x, 30, 130, 30), Press = () => { Net.Note("answer", answer); Close(); } });
            x += 150;
        }
        foreach (var n in new[] { 1, 2 }) Add(new Part { Name = "More", NewId = true, Place = new Rectangle(20 + 150 * (n - 1), 75, 60, 25), Press = () => { Net.Note("more", n); BackColor = Color.Orange; } });
        Active = "Keep old format";
    }

    protected override void WndProc(ref Message m)
    {
        if (m.Msg != 0x100) { base.WndProc(ref m); return; }
        Net.Note("question key", (int)m.WParam);
        if ((int)m.WParam == 27) Close();
    }
}

// Its cells take keys and letters without a field. Enter goes one row down, by WM_KEYDOWN and by WM_CHAR too, so it must not get both. quiet: it tells
// nobody that it has changed, and only its picture shows it. letter: it hears Enter only as WM_CHAR. While its question is open, it names the
// controls of that as its own too. open: it stays in use meanwhile. lost: after a text or a click no control says that it has the focus, as in LibreOffice, and secret: one of them is
// for a password. signs: that one comes with the first Enter. valued: its cells tell their text. clock: something moves in it all the time.
class SheetWindow : DrawsItself
{
    readonly bool quiet, letter, open, lost, signs, valued;
    int beat;
    Part cell;
    readonly Dictionary<Point, string> texts = new Dictionary<Point, string>();
    Point at;
    bool marked;

    [DllImport("user32.dll")] static extern void NotifyWinEvent(int what, IntPtr window, int kind, int part);

    protected override bool ShowWithoutActivation { get { return true; } }

    public SheetWindow(string[] args)
    {
        lost = args.Contains("lost");
        quiet = lost || args.Contains("quiet");
        letter = args.Contains("letter");
        open = args.Contains("open");
        signs = args.Contains("signs");
        valued = args.Contains("valued");
        var ticks = new Timer { Interval = 30, Enabled = args.Contains("clock") };
        ticks.Tick += (s, e) => { beat++; Invalidate(); };
        Text = "Net sheet";
        StartPosition = FormStartPosition.Manual;
        Bounds = new Rectangle(60, 60, 640, 420);
        Add(new Part { Name = "Sheet tools", Kind = Part.MenuItem, Place = new Rectangle(10, 5, 90, 20) });
        Add(new Part { Name = "Mark it", Place = new Rectangle(10, 35, 60, 30), Press = () => { marked = !marked; Invalidate(); } });
        Add(new Part { Name = "Wrap text", Kind = Part.CheckBox, Place = new Rectangle(90, 35, 60, 30), Press = () => { marked = !marked; Invalidate(); } });
        Add(new Part { Name = "Save sheet", Place = new Rectangle(170, 35, 60, 30), Press = Ask });
        Add(new Part { Name = "Sheet one", Kind = Part.Table, Place = new Rectangle(10, 80, 600, 240) });
        if (args.Contains("secret")) AddSecret();
        Go(0, 0);
        Shown += (s, e) => Net.Note("ready", Handle.ToInt64());
    }

    void AddSecret() { Add(new Part { Name = "Key of the sheet", Kind = Part.Edit, Place = new Rectangle(250, 35, 60, 30) }); }

    void Ask()
    {
        var question = new QuestionWindow();
        question.Shown += (s, e) =>
        {
            foreach (var part in question.Parts) Add(new Part { Name = part.Name, Place = RectangleToClient(question.RectangleToScreen(part.Place)) });
            Active = question.Active;
            Net.Note("question", 1);
        };
        question.FormClosed += (s, e) =>
        {
            Parts.RemoveAll(part => part.Kind == Part.Button && question.Parts.Any(own => own.Name == part.Name));
            Go(0, 0);
        };
        if (open) question.Show(this); else question.ShowDialog(this);
    }

    void Go(int right, int down)
    {
        at.Offset(right, down);
        Parts.Remove(cell); // each cell is a control of its own, and only the one with the focus is told
        cell = new Part { Kind = Part.Custom, Name = "Cell " + (char)('A' + at.X) + (at.Y + 1), Place = new Rectangle(10 + at.X * 100, 80 + at.Y * 24, 100, 24) };
        if (valued) cell.Shows = () => { string text; return texts.TryGetValue(at, out text) ? text : ""; };
        Add(cell);
        Active = lost && IsHandleCreated ? "" : cell.Name;
        Net.Note("cell", cell.Name);
        Invalidate();
        if (!quiet && IsHandleCreated) NotifyWinEvent(0x8005, Handle, -4, 0); // EVENT_OBJECT_FOCUS
    }

    protected override void ClickedAt(Point place)
    {
        var to = new Point((place.X - 10) / 100, (place.Y - 80) / 24);
        if (place.Y >= 80 && to != at) Go(to.X - at.X, to.Y - at.Y);
    }

    protected override void WndProc(ref Message m)
    {
        var key = (int)(long)m.WParam;
        if (m.Msg == 0x100)
        {
            if (key == 13 && !letter) Go(-at.X, 1);
            if (key == 13 && signs) AddSecret();
            if (key == 9) Go(1, 0);
        }
        else if (m.Msg == 0x102)
        {
            if (key == 13) Go(-at.X, 1);
            if (key < 32) return;
            if (lost) Active = "";
            string text;
            texts.TryGetValue(at, out text);
            texts[at] = text + (char)key;
            Net.Note("text", string.Join("|", texts.OrderBy(one => one.Key.Y).ThenBy(one => one.Key.X).Select(one => one.Value)));
            Invalidate();
        }
        else base.WndProc(ref m);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        base.OnPaint(e);
        if (marked) e.Graphics.FillRectangle(Brushes.Orange, 10, 35, 60, 30);
        if (beat > 0) e.Graphics.FillRectangle(Brushes.Orange, 10 + beat * 7 % 500, 335, 40, 30);
        foreach (var one in texts) e.Graphics.DrawString(one.Value, Font, Brushes.Black, 10 + one.Key.X * 100, 84 + one.Key.Y * 24);
        e.Graphics.DrawRectangle(Pens.Black, cell.Place);
    }
}

// A look at the window asks for its name after all the others.
class Last : Panel
{
    public Action Asked;

    class Peer : ControlAccessibleObject
    {
        public Peer(Last last) : base(last) { }

        public override string Name { get { ((Last)Owner).Asked(); return "Last"; } }
    }

    protected override AccessibleObject CreateAccessibilityInstance() { return new Peer(this); }
}

class FormsWindow : Form
{
    protected override bool ShowWithoutActivation { get { return true; } }

    readonly ListView files = new ListView { View = View.Details, FullRowSelect = true, HideSelection = false, AccessibleName = "Files", Bounds = new Rectangle(220, 40, 420, 150) };
    readonly TreeView tree = new TreeView { AccessibleName = "Folders", HideSelection = false, Bounds = new Rectangle(10, 40, 200, 150) };
    readonly DataGridView grid = new DataGridView { AccessibleName = "People", AllowUserToAddRows = false, SelectionMode = DataGridViewSelectionMode.FullRowSelect, Bounds = new Rectangle(220, 200, 420, 150) };

    static ToolStripMenuItem Entry(string text, params ToolStripItem[] inner)
    {
        var entry = new ToolStripMenuItem(text);
        entry.DropDownItems.AddRange(inner);
        if (inner.Length == 0) entry.Click += (s, e) => Net.Note("strip", entry.Text);
        return entry;
    }

    // It says which file the dialog takes, writes into it, and leaves the dialog open: so Windows does not note the file for the user.
    void AskForFile(string kind, string file)
    {
        var ask = kind.EndsWith("open") ? (FileDialog)new OpenFileDialog() : new SaveFileDialog();
        ask.AutoUpgradeEnabled = kind.StartsWith("now");
        ask.Title = "Choose the file";
        ask.InitialDirectory = Path.GetDirectoryName(file);
        ask.FileName = Path.GetFileName(file);
        ask.FileOk += (s, e) => { e.Cancel = true; File.AppendAllText(ask.FileName, "new"); Net.Note("chosen", Path.GetFileName(ask.FileName)); };
        ask.ShowDialog(this);
    }

    public FormsWindow(bool gone, string dialog, string file)
    {
        Text = "Net forms";
        StartPosition = FormStartPosition.Manual;
        Bounds = new Rectangle(60, 60, 680, 560);
        EventHandler told = (s, e) => Net.Note("menu", ((MenuItem)s).Text);
        var mark = new MenuItem("Mark &as", new[] { new MenuItem("Counted", told), new MenuItem("Missing", told) }) { Enabled = false };
        var late = new MenuItem("&View", new[] { new MenuItem("empty") });
        late.Popup += (s, e) => { late.MenuItems.Clear(); late.MenuItems.Add(new MenuItem("Made on opening", told)); };
        Menu = new MainMenu(new[] {
            new MenuItem("&File", new[] { new MenuItem("&Save", told, Shortcut.CtrlS), new MenuItem("Save as...", told), new MenuItem("-"), new MenuItem("Refresh", told, Shortcut.F5) { Checked = true } }),
            new MenuItem("&Item", new[] { mark, new MenuItem("Clear mark", told), new MenuItem("Same", told), new MenuItem("Same", told) }), late });
        var strip = new MenuStrip { Dock = DockStyle.None, Location = new Point(10, 5) };
        var export = Entry("Export page");
        export.ShortcutKeys = Keys.Control | Keys.E;
        strip.Items.AddRange(new ToolStripItem[] { Entry("Tools", export, new ToolStripSeparator(), Entry("More", Entry("Deep entry"))), Entry("Help me", Entry("About the program"), Entry("Same name"), Entry("Same name")) });
        Controls.Add(strip);

        foreach (var hall in new[] { "North", "South" }) tree.Nodes.Add(new TreeNode(hall, new[] { new TreeNode("waiting") }));
        tree.BeforeExpand += (s, e) => { e.Node.Nodes.Clear(); e.Node.Nodes.AddRange(new[] { "one", "two" }.Select(n => new TreeNode(e.Node.Text + " " + n)).ToArray()); };
        tree.AfterExpand += (s, e) => Net.Note("open", e.Node.Text);
        tree.AfterCollapse += (s, e) => Net.Note("closed", e.Node.Text);
        tree.AfterSelect += (s, e) => Net.Note("tree", e.Node.Text);
        Controls.Add(tree);

        foreach (var column in new[] { "Name", "Size", "State" }) files.Columns.Add(column, 120);
        foreach (var row in new[] { "Cable drum|12|", "Work lamp||new", "Tool box|7|old" }) files.Items.Add(new ListViewItem(row.Split('|')));
        files.SelectedIndexChanged += (s, e) => { mark.Enabled = files.SelectedItems.Count > 0; if (mark.Enabled) Net.Note("file", files.SelectedItems[0].Text); };
        files.ContextMenu = new ContextMenu(new[] { new MenuItem("Rename", (s, e) => Net.Note("renamed", files.SelectedItems[0].Text)) });
        tree.ContextMenu = new ContextMenu(new[] { new MenuItem("Fold up", (s, e) => Net.Note("folded", tree.SelectedNode.Text)) });
        files.ItemActivate += (s, e) => Net.Note("activated", files.FocusedItem.Text);
        files.ItemDrag += (s, e) => Net.Note("carry", files.DoDragDrop("a row", DragDropEffects.All).ToString());
        files.ColumnWidthChanged += (s, e) => Net.Note("column", files.Columns[e.ColumnIndex].Width);
        Controls.Add(files);

        foreach (var column in new[] { "Person", "Town" }) grid.Columns.Add(column, column);
        grid.Columns[0].ReadOnly = true;
        grid.CellValueChanged += (s, e) => Text = "*Net forms"; // not saved
        grid.CellValueChanged += (s, e) => Net.Note("town", grid.Rows[e.RowIndex].Cells[0].Value + ": " + grid.Rows[e.RowIndex].Cells[1].Value);
        for (var i = 1; i <= 80; i++) grid.Rows.Add("Person " + i, i % 2 == 0 ? "Ghent" : "Graz");
        grid.SelectionChanged += (s, e) => { if (grid.SelectedRows.Count > 0) Net.Note("person", grid.SelectedRows[0].Cells[0].Value); };
        Controls.Add(grid);
        Controls.Add(new Drawing { Bounds = new Rectangle(10, 200, 200, 150), Name = "drawing" });
        var press = new Button { Text = "Press me", Bounds = new Rectangle(10, 360, 100, 30) };
        press.Click += (s, e) => Net.Note("press", 1);
        press.MouseDoubleClick += (s, e) => { press.Text = "Pressed twice"; Net.Note("press twice", 1); };
        press.ContextMenuStrip = new ContextMenuStrip();
        press.ContextMenuStrip.Items.AddRange(new ToolStripItem[] { Entry("Copy it"), Entry("Not now"), new ToolStripSeparator(), Entry("Further", Entry("Deeper")) });
        press.ContextMenuStrip.Items[1].Enabled = false;
        press.ContextMenuStrip.Closed += (s, e) => Net.Note("strip closed", 1);
        Controls.Add(press);
        var box = new GroupBox { Text = "Keep changes", Bounds = new Rectangle(10, 395, 200, 60) };
        var keep = new Button { Text = "Keep changes", Bounds = new Rectangle(10, 22, 120, 30) };
        keep.Click += (s, e) => { Text = "Net forms"; Net.Note("kept", 1); };
        box.Controls.Add(keep);
        Controls.Add(box);
        Controls.Add(new Panel { Bounds = new Rectangle(220, 360, 100, 60), BackColor = Color.Beige });
        var sheet = new TabPage("Sheet"); // a row of tabs says that the mouse goes through it, also over its pages
        var inside = new Button { Text = "Inside", Bounds = new Rectangle(10, 10, 100, 30) };
        inside.Click += (s, e) => Net.Note("inside", 1);
        sheet.Controls.Add(inside);
        var tabs = new TabControl { Bounds = new Rectangle(340, 360, 160, 100) };
        tabs.TabPages.Add(sheet);
        Controls.Add(tabs);
        var split = new Splitter { Width = 8, BackColor = Color.Gray };
        split.SplitterMoved += (s, e) => Net.Note("split", split.SplitPosition);
        var halves = new Panel { Bounds = new Rectangle(340, 464, 200, 30), BackColor = Color.White };
        halves.Controls.AddRange(new Control[] { split, new Panel { Dock = DockStyle.Left, Width = 80, BackColor = Color.Beige } });
        Controls.Add(halves);
        if (Environment.GetCommandLineArgs().Contains("usual")) Controls.Add(new Button { Text = "Undo last", Bounds = new Rectangle(510, 430, 100, 30) });
        if (gone) Controls.Add(new Last { Bounds = new Rectangle(510, 360, 100, 60), Asked = files.Dispose });
        Shown += (s, e) => { Net.Note("ready", Handle.ToInt64()); if (dialog != "") BeginInvoke((Action)(() => AskForFile(dialog, file))); };
    }
}

class Row
{
    public string Name { get; set; }
    public string Owner { get; set; }
    public string State { get; set; }
}

// late: it goes to an entry only 3.5 s after it was asked, and each look at the window takes 2 s in that time. astray: it goes to another entry.
// pages: it does not hand out its entries, so a look has to go through it page by page.
class Towns : C.ListBox
{
    public static string Day = "";
    public static DateTime Busy;

    protected override P.AutomationPeer OnCreateAutomationPeer() { return Day == "" ? base.OnCreateAutomationPeer() : new TownsPeer(this); }
}

class TownsPeer : P.ListBoxAutomationPeer
{
    public TownsPeer(Towns list) : base(list) { }

    protected override P.ItemAutomationPeer CreateItemAutomationPeer(object item) { return new TownPeer(item, this); }

    public override object GetPattern(P.PatternInterface pattern)
    {
        if (pattern == P.PatternInterface.ItemContainer && Towns.Day == "pages") return null;
        var it = base.GetPattern(pattern);
        return pattern == P.PatternInterface.Scroll && Environment.GetCommandLineArgs().Contains("stuck") ? new StuckScroll((IScrollProvider)it) : it;
    }
}

// A list that goes two pages down and then stands.
class StuckScroll : IScrollProvider
{
    static int pages;
    readonly IScrollProvider inner;

    public StuckScroll(IScrollProvider inner) { this.inner = inner; }

    public void Scroll(W.Automation.ScrollAmount across, W.Automation.ScrollAmount down)
    {
        if (++pages < 3) inner.Scroll(across, down);
    }

    public void SetScrollPercent(double across, double down) { inner.SetScrollPercent(across, down); }
    public double HorizontalScrollPercent { get { return inner.HorizontalScrollPercent; } }
    public double VerticalScrollPercent { get { return inner.VerticalScrollPercent; } }
    public double HorizontalViewSize { get { return inner.HorizontalViewSize; } }
    public double VerticalViewSize { get { return inner.VerticalViewSize; } }
    public bool HorizontallyScrollable { get { return inner.HorizontallyScrollable; } }
    public bool VerticallyScrollable { get { return inner.VerticallyScrollable; } }
}

class TownPeer : P.ListBoxItemAutomationPeer, IVirtualizedItemProvider
{
    public TownPeer(object item, P.SelectorAutomationPeer list) : base(item, list) { }

    void IVirtualizedItemProvider.Realize()
    {
        var list = (Towns)ItemsControlAutomationPeer.Owner;
        if (Towns.Day != "late") { list.ScrollIntoView(list.Items[300]); return; }
        Towns.Busy = DateTime.Now.AddSeconds(4);
        new DispatcherTimer(TimeSpan.FromSeconds(3.5), DispatcherPriority.Send, (s, e) => { ((DispatcherTimer)s).Stop(); list.ScrollIntoView(Item); }, list.Dispatcher);
    }
}

class SlowText : C.TextBlock
{
    public static bool Looked;

    class Peer : P.TextBlockAutomationPeer
    {
        public Peer(SlowText text) : base(text) { }

        protected override string GetNameCore()
        {
            if (DateTime.Now < Towns.Busy) System.Threading.Thread.Sleep(2200);
            Looked = true;
            return base.GetNameCore();
        }
    }

    protected override P.AutomationPeer OnCreateAutomationPeer() { return new Peer(this); }
}

// A row whose name says more than the text in it, which is only in the raw tree. The name of the last one is another at each look.
class Invoice : C.ListBoxItem
{
    static int looks;
    readonly string text;

    class Peer : P.ListBoxItemWrapperAutomationPeer
    {
        public Peer(Invoice row) : base(row) { }
        protected override string GetNameCore() { var text = Owner.ToString(); return text + (text[0] == 'B' ? ", " + ++looks + " files" : ", paid"); }
    }

    public Invoice(string text)
    {
        this.text = text;
        var shown = new W.FrameworkElementFactory(typeof(C.TextBlock));
        shown.SetValue(C.TextBlock.TextProperty, text);
        Template = new C.ControlTemplate(typeof(C.ListBoxItem)) { VisualTree = shown };
    }

    public override string ToString() { return text; }
    protected override P.AutomationPeer OnCreateAutomationPeer() { return new Peer(this); }
}

// They refuse the first two uses, as the controls on a page of the Windows settings that has just opened. "Breaks" also changes the window at each one.
class Unready : C.Button
{
    static int uses;

    public static void Use(string name)
    {
        Net.Note("wpf asked " + name, ++uses);
        if (name == "Breaks") W.Application.Current.MainWindow.Title += "!";
        if (uses < 3) throw new InvalidOperationException();
    }

    class Peer : P.ButtonAutomationPeer, IInvokeProvider
    {
        public Peer(C.Button button) : base(button) { }
        void IInvokeProvider.Invoke() { Use((string)((C.Button)Owner).Content); Net.Note("wpf used", 1); }
    }

    protected override P.AutomationPeer OnCreateAutomationPeer() { return new Peer(this); }
}

// It only opens something, and its code fails too.
class UnreadyOpener : C.Button
{
    class Peer : P.ButtonAutomationPeer, IExpandCollapseProvider
    {
        public Peer(C.Button button) : base(button) { }
        public override object GetPattern(P.PatternInterface pattern) { return pattern == P.PatternInterface.ExpandCollapse ? this : null; }
        void IExpandCollapseProvider.Expand() { Unready.Use((string)((C.Button)Owner).Content); }
        void IExpandCollapseProvider.Collapse() { }
        W.Automation.ExpandCollapseState IExpandCollapseProvider.ExpandCollapseState { get { return W.Automation.ExpandCollapseState.Collapsed; } }
    }

    protected override P.AutomationPeer OnCreateAutomationPeer() { return new Peer(this); }
}

class UnreadyBox : C.ComboBox
{
    class Peer : P.ComboBoxAutomationPeer, IExpandCollapseProvider
    {
        public Peer(C.ComboBox box) : base(box) { }
        C.ComboBox Box { get { return (C.ComboBox)Owner; } }
        void IExpandCollapseProvider.Expand() { Unready.Use(W.Automation.AutomationProperties.GetName(Box)); Box.IsDropDownOpen = true; }
        void IExpandCollapseProvider.Collapse() { Box.IsDropDownOpen = false; }
        W.Automation.ExpandCollapseState IExpandCollapseProvider.ExpandCollapseState { get { return Box.IsDropDownOpen ? W.Automation.ExpandCollapseState.Expanded : W.Automation.ExpandCollapseState.Collapsed; } }
    }

    protected override P.AutomationPeer OnCreateAutomationPeer() { return new Peer(this); }
}

class WpfWindow : W.Window
{
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool SetWindowText(IntPtr window, string text);

    static C.MenuItem Entry(string text, params object[] inner)
    {
        var entry = new C.MenuItem { Header = text };
        foreach (var one in inner) entry.Items.Add(one);
        if (Environment.GetCommandLineArgs().Contains("titled")) entry.IsVisibleChanged += (s, e) =>
        {
            var source = (W.Interop.HwndSource)W.PresentationSource.FromVisual(entry);
            if (source != null && !(source.RootVisual is W.Window)) SetWindowText(source.Handle, "PopupHost");
        };
        if (inner.Length == 0) entry.Click += (s, e) => { if (e.Source == s) Net.Note("wpf menu", text); };
        return entry;
    }

    public WpfWindow()
    {
        var small = Environment.GetCommandLineArgs().Contains("small");
        var direct = Environment.GetCommandLineArgs().Where(arg => arg.StartsWith("entry:")).Select(arg => arg.Substring(6)).FirstOrDefault() ?? "Direct";
        Title = "Net wpf";
        ShowActivated = false;
        WindowStartupLocation = W.WindowStartupLocation.Manual;
        Left = 60; Top = 60; Width = 760; Height = 620;
        var save = Entry("_Save");
        save.InputGestureText = "Ctrl+S";
        var off = Entry("Print");
        off.IsEnabled = false;
        var bold = Entry("Bold");
        bold.IsCheckable = bold.IsChecked = true;
        var menu = new C.Menu();
        foreach (var entry in new[] { Entry("_File", save, Entry("Export page"), off, new C.Separator(), Entry("Recent", Entry("first.txt"), Entry("second.txt"))), Entry("_Edit", bold), Entry(direct) }) menu.Items.Add(entry);

        // the name of a row is that of its class, as in most programs; only its cells say what it is
        var grid = new C.DataGrid { AutoGenerateColumns = false, IsReadOnly = true, SelectionMode = C.DataGridSelectionMode.Single, Height = 190, RowHeight = 26 };
        foreach (var name in new[] { "Name", "Owner", "State" }) grid.Columns.Add(new C.DataGridTextColumn { Header = name, Binding = new W.Data.Binding(name), Width = 160 });
        var rows = Enumerable.Range(1, 200).Select(i => new Row { Name = "Project " + i, Owner = i % 3 == 0 ? "" : "Owner " + i % 7, State = i % 2 == 0 ? "open" : "done" }).ToList();
        foreach (var at in new[] { 60, 75 }) rows.Insert(at, new Row { Name = "Copy", Owner = "", State = "" }); // two that show the same
        rows.Add(new Row { Name = "Town", Owner = "", State = "" }); // the list below has longer names with it in sight
        grid.ItemsSource = rows;
        grid.SelectionChanged += (s, e) => { if (grid.SelectedItem != null) Net.Note("wpf row", ((Row)grid.SelectedItem).Name); };
        var list = new Towns { Height = 90 };
        W.Automation.AutomationProperties.SetName(list, "Towns");
        for (var i = 1; i <= (Environment.GetCommandLineArgs().Contains("short") ? 40 : 500); i++) list.Items.Add("Town " + i);
        if (Environment.GetCommandLineArgs().Contains("seat")) list.Items.Add("Window seat");
        list.SelectionChanged += (s, e) => Net.Note("wpf town", list.SelectedItem);
        if (Environment.GetCommandLineArgs().Contains("slow")) list.AddHandler(C.ScrollViewer.ScrollChangedEvent, new C.ScrollChangedEventHandler((s, e) => { if (e.VerticalChange != 0) System.Threading.Thread.Sleep(400); }));
        if (Towns.Day == "pages")
        {
            // as in File Explorer: a cell with the name of its column, whose text is only a value
            var name = new W.FrameworkElementFactory(typeof(C.TextBlock));
            name.SetBinding(C.TextBlock.TextProperty, new W.Data.Binding());
            var code = new W.FrameworkElementFactory(typeof(C.TextBox));
            code.SetValue(W.Automation.AutomationProperties.NameProperty, "Code");
            code.SetValue(C.TextBox.IsReadOnlyProperty, true);
            code.SetBinding(C.TextBox.TextProperty, new W.Data.Binding { StringFormat = "Code of {0}", Mode = W.Data.BindingMode.OneWay });
            var both = new W.FrameworkElementFactory(typeof(C.StackPanel));
            both.AppendChild(name);
            both.AppendChild(code);
            list.ItemTemplate = new W.DataTemplate { VisualTree = both };
        }
        var stops = new C.ListBox { Height = 40 };
        W.Automation.AutomationProperties.SetName(stops, "Stops");
        for (var i = 1; i <= 60; i++) stops.Items.Add("Stop " + i);
        stops.Items.Add("Town 400"); // the list of towns has it too
        stops.SelectionChanged += (s, e) => Net.Note("wpf stop", stops.SelectedItem);
        var tree = new C.TreeView { Height = 90 };
        if (Towns.Day == "pages") // it begins with entries that have nothing in them, and makes the last ones only when they are in sight
        {
            C.VirtualizingStackPanel.SetIsVirtualizing(tree, true);
            tree.AddHandler(C.ScrollViewer.ScrollChangedEvent, new C.ScrollChangedEventHandler((s, e) => { if (e.VerticalChange != 0) Net.Note("wpf tree moved", (int)e.VerticalOffset); }));
            for (var i = 1; i <= 30; i++) tree.Items.Add(new C.TreeViewItem { Header = "Room " + i });
        }
        foreach (var hall in new[] { "East", "West" })
        {
            var node = new C.TreeViewItem { Header = hall };
            node.Items.Add(new C.TreeViewItem { Header = hall + " shelf" });
            node.Expanded += (s, e) => Net.Note("wpf open", hall);
            tree.Items.Add(node);
        }
        var due = new C.DatePicker { SelectedDate = new DateTime(2027, 3, 14) };
        W.Automation.AutomationProperties.SetName(due, "Due date");
        due.SelectedDateChanged += (s, e) => Net.Note("wpf due", due.SelectedDate == null ? "" : due.SelectedDate.Value.ToString("yyyy-MM-dd"));
        var canvas = new C.Canvas { Height = 80, Background = W.Media.Brushes.Beige };
        var spot = new W.Shapes.Rectangle { Width = 60, Height = 30, Fill = W.Media.Brushes.PaleGreen };
        C.Canvas.SetLeft(spot, 20); C.Canvas.SetTop(spot, 10);
        canvas.Children.Add(spot);
        canvas.MouseLeftButtonDown += (s, e) =>
        {
            var p = e.GetPosition(canvas);
            Net.Note("wpf down", (int)p.X + "," + (int)p.Y);
            if (spot.IsMouseOver || new W.Rect(20, 10, 60, 30).Contains(p)) spot.Fill = W.Media.Brushes.IndianRed;
        };
        var press = new C.Button { Content = "Press me", Width = 100 };
        press.Click += (s, e) => Net.Note("wpf press", 1);
        press.ContextMenu = new C.ContextMenu();
        foreach (var entry in new[] { Entry("Copy it"), Entry("Further", Entry("Deeper")) }) press.ContextMenu.Items.Add(entry);
        press.ContextMenu.Closed += (s, e) => Net.Note("wpf closed", 1);
        if (Environment.GetCommandLineArgs().Contains("busy")) press.ContextMenuOpening += (s, e) => System.Threading.Thread.Sleep(2500);
        list.ContextMenu = new C.ContextMenu();
        list.ContextMenu.Items.Add(Entry("Visit"));
        list.ContextMenu.Opened += (s, e) => Net.Note("wpf visit", list.SelectedItem);
        var later = new C.Button { Content = "Make a box", Width = 100 }; // it comes a moment after the click, with the name of a row that is out of sight
        var beside = new C.StackPanel { Orientation = C.Orientation.Horizontal };
        foreach (var part in new[] { press, later }) beside.Children.Add(part);
        later.Click += (s, e) => new DispatcherTimer(TimeSpan.FromSeconds(0.3), DispatcherPriority.Send, (timer, now) =>
        {
            ((DispatcherTimer)timer).Stop();
            var box = new C.CheckBox { Content = "Town 345" };
            box.Checked += (o, on) => Net.Note("wpf box", true);
            beside.Children.Add(box);
        }, Dispatcher);
        var place = new C.TextBox(); // as the address bar of File Explorer
        W.Automation.AutomationProperties.SetName(place, "Place");
        place.GotKeyboardFocus += (s, e) => place.Text = "the old place";
        place.KeyDown += (s, e) => { if (e.Key == W.Input.Key.Enter) Net.Note("wpf place", place.Text); };
        // these use a text only when the focus has left them, and the second one takes only numbers
        var title = new C.TextBox { Width = 120 };
        W.Automation.AutomationProperties.SetName(title, "Title");
        title.LostKeyboardFocus += (s, e) => Net.Note("wpf title", title.Text);
        var count = new C.TextBox { Width = 60, Text = "5" };
        W.Automation.AutomationProperties.SetName(count, "Count");
        count.LostKeyboardFocus += (s, e) => { int n; if (!int.TryParse(count.Text, out n)) count.Text = "5"; Net.Note("wpf count", count.Text); };
        var lines = new C.TextBox { Width = 120, AcceptsTab = true };
        W.Automation.AutomationProperties.SetName(lines, "Lines");
        foreach (var field in new[] { title, count, lines }) beside.Children.Add(field);
        if (Environment.GetCommandLineArgs().Contains("unready"))
        {
            foreach (var name in new[] { "Pause", "Breaks" })
            {
                var box = new UnreadyBox { Width = 90 };
                W.Automation.AutomationProperties.SetName(box, name);
                foreach (var time in new[] { "5 seconds", "7 seconds" }) box.Items.Add(time);
                box.SelectionChanged += (s, e) => Net.Note("wpf " + name.ToLower(), box.SelectedItem);
                beside.Children.Add(box);
            }
            beside.Children.Add(new Unready { Content = "Starts" });
            beside.Children.Add(new UnreadyOpener { Content = "Opens" });
            list.SelectionChanged += (s, e) => { throw new InvalidOperationException(); }; // after the row is chosen
        }
        if (Environment.GetCommandLineArgs().Contains("pad")) foreach (var name in new[] { "7", "Eight", "9 WXYZ", "Five", "2 abc", "Digit 4", "Clear entry" })
        {
            var key = new C.Button { Content = name == "Eight" ? "8" : name == "Digit 4" ? "" : name };
            if (name == "Five")
            {
                var both = new C.StackPanel();
                foreach (var text in new[] { "JKL", "5" }) both.Children.Add(new C.TextBlock { Text = text });
                key.Content = both;
            }
            W.Automation.AutomationProperties.SetName(key, name);
            key.Click += (s, e) => Net.Note("wpf key", name);
            beside.Children.Add(key);
        }
        if (Environment.GetCommandLineArgs().Contains("titled")) beside.Children.Add(new C.Button { Content = "second.txt", IsEnabled = false });
        if (Environment.GetCommandLineArgs().Contains("usual")) foreach (var name in new[] { "Copy row", "Gallery" }) beside.Children.Add(new C.Button { Content = name });
        var styled = new C.RichTextBox { Width = 120 }; // it has no value for UI Automation
        W.Automation.AutomationProperties.SetName(styled, "Styled");
        styled.TextChanged += (s, e) => Net.Note("wpf styled", new W.Documents.TextRange(styled.Document.ContentStart, styled.Document.ContentEnd).Text.Trim());
        beside.Children.Add(styled);
        // a field in a row that does not take the focus, as the one for the new name of a file
        var newName = new C.TextBox { Text = "old.txt", Width = 200, Focusable = false };
        W.Automation.AutomationProperties.SetName(newName, "File name");
        newName.TextChanged += (s, e) => Net.Note("wpf file", newName.Text);
        var file = new C.ListBoxItem { Content = newName };
        W.Automation.AutomationProperties.SetName(file, "old.txt");
        var files = new C.ListBox { Height = 34 };
        files.Items.Add(file);
        var page = new C.StackPanel();
        foreach (var part in small ? new W.UIElement[] { list, beside } : new W.UIElement[] { menu, grid, list, tree, due, canvas, beside, place, files, stops }) page.Children.Add(part);
        Content = page;
        if (Environment.GetCommandLineArgs().Contains("built"))
        {
            var invoices = new C.ListBox { Height = 90 };
            W.Automation.AutomationProperties.SetName(invoices, "Invoices");
            C.VirtualizingStackPanel.SetIsVirtualizing(invoices, false);
            invoices.Items.Add(new Invoice("Backup running"));
            for (var i = 11; i < 40; i++) invoices.Items.Add(new Invoice("Invoice " + i));
            invoices.SelectionChanged += (s, e) => Net.Note("wpf invoice", invoices.SelectedItem.ToString());
            page.Children.Add(invoices);
        }
        if (Towns.Day != "")
        {
            // the user has gone to the middle of the list; a field in a row tells of its own scrolling too
            double start = 0;
            var there = false;
            page.Children.Add(new SlowText { Text = "Foot note" });
            if (Environment.GetCommandLineArgs().Contains("stuck"))
            {
                var copies = new C.ListBox { ItemTemplate = list.ItemTemplate };
                W.Automation.AutomationProperties.SetName(copies, "Copies");
                foreach (var name in new[] { "Town 900", "Copy of Town 900" }) copies.Items.Add(name);
                copies.SelectionChanged += (s, e) => Net.Note("wpf town", copies.SelectedItem);
                page.Children.Add(copies);
            }
            list.AddHandler(C.ScrollViewer.ScrollChangedEvent, new C.ScrollChangedEventHandler((s, e) => { if (((W.FrameworkElement)e.OriginalSource).TemplatedParent != list) return; if (there) Net.Note("wpf moved", (int)(e.VerticalOffset - start)); else start = e.VerticalOffset; }));
            ContentRendered += (s, e) => { list.ScrollIntoView(list.Items[list.Items.Count * 2 / 5 - 1]); UpdateLayout(); there = true; };
            var silent = Environment.GetCommandLineArgs().Contains("silent");
            W.Interop.HwndSourceHook hook = (IntPtr window, int message, IntPtr w, IntPtr l, ref bool handled) =>
            {
                if (message == 0 && silent && SlowText.Looked) { silent = false; System.Threading.Thread.Sleep(4600); } // WM_NULL: the question whether it answers
                return IntPtr.Zero;
            };
            SourceInitialized += (s, e) => W.Interop.HwndSource.FromHwnd(new W.Interop.WindowInteropHelper(this).Handle).AddHook(hook);
        }
        ContentRendered += (s, e) => Net.Note("ready", new W.Interop.WindowInteropHelper(this).Handle.ToInt64());
    }
}

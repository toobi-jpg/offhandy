// The windows for hands_tests.py. Each writes down what it gets from the mouse and the keyboard, one line for each event.
//   hands_window.exe form|canvas|rich|drops|slow TITLE X Y WIDTH HEIGHT LOG     slow is a canvas that comes after 2.5 s
using System;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;

static class Program {
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr context);
    static StreamWriter log;

    public static void Say(string line) {
        lock (log) { log.WriteLine(line.Replace("\r\n", "\\n").Replace("\n", "\\n").Replace("\r", "\\n")); log.Flush(); }
    }

    [STAThread]
    static void Main(string[] a) {
        SetProcessDpiAwarenessContext((IntPtr)(-4));
        log = new StreamWriter(new FileStream(a[6], FileMode.Create, FileAccess.Write, FileShare.ReadWrite), new UTF8Encoding(false));
        Application.EnableVisualStyles();
        if (a[0] == "slow") Thread.Sleep(2500);
        Application.Run(a[0] == "form" ? new Form1(a) : a[0] == "rich" ? (Base)new Rich(a) : a[0] == "drops" ? (Base)new Drops(a) : new Canvas(a));
    }
}

class Base : Form {
    const int WM_APP = 0x8000;
    protected Button save;

    public Base(string[] a) {
        Text = a[1];
        AutoScaleMode = AutoScaleMode.None;
        StartPosition = FormStartPosition.Manual;
        Bounds = new Rectangle(int.Parse(a[2]), int.Parse(a[3]), int.Parse(a[4]), int.Parse(a[5]));
        Shown += delegate { Program.Say("ready " + Handle); };
        Activated += delegate { Program.Say("active"); };
        Deactivate += delegate { Program.Say("inactive"); };
    }

    protected override void WndProc(ref Message m) {
        if (m.Msg == WM_APP) Thread.Sleep((int)m.WParam); // hangs
        else if (m.Msg == WM_APP + 1) save.Text = save.Text == "Save" ? "Erase" : "Save";
        else base.WndProc(ref m);
    }
}

// A window that names nothing, as a game.
class Canvas : Base {
    public Canvas(string[] a) : base(a) {
        BackColor = Color.FromArgb(20, 40, 60);
        ImeMode = ImeMode.Off;
    }

    protected override void OnPaint(PaintEventArgs e) {
        e.Graphics.FillRectangle(Brushes.Orange, 100, 100, 40, 30);
    }

    static string At(MouseEventArgs e) { return e.Button.ToString().ToLower() + " " + e.X + "," + e.Y; }
    protected override void OnMouseDown(MouseEventArgs e) { Program.Say((e.Clicks == 2 ? "double " : "down ") + At(e)); }
    protected override void OnMouseUp(MouseEventArgs e) { Program.Say("up " + At(e)); }
    protected override void OnMouseMove(MouseEventArgs e) { Program.Say("move " + At(e)); }
    protected override void OnMouseWheel(MouseEventArgs e) { Program.Say("wheel " + e.Delta + " " + e.X + "," + e.Y); }
    protected override void OnKeyDown(KeyEventArgs e) { Program.Say("key " + e.KeyData); }
    protected override void OnKeyUp(KeyEventArgs e) { Program.Say("keyup " + e.KeyCode); }
    protected override void OnKeyPress(KeyPressEventArgs e) { Program.Say("char " + (int)e.KeyChar); }
    protected override bool IsInputKey(Keys key) { return true; }
}

// Every press of the button drags a file, and the window takes it too.
class Drops : Base {
    public Drops(string[] a) : base(a) {
        AllowDrop = true;
        MouseDown += delegate { Program.Say("done " + DoDragDrop(new DataObject(DataFormats.FileDrop, new[] { @"C:\none.txt" }), DragDropEffects.Copy)); };
        DragOver += delegate(object sender, DragEventArgs e) { e.Effect = DragDropEffects.Copy; Program.Say("over"); };
        DragDrop += delegate { Program.Say("drop"); };
        KeyDown += delegate(object sender, KeyEventArgs e) { Program.Say("key " + e.KeyData); };
    }
}

// A rich edit field that shows each l only after 0.9 s, although it answers all the time, and never a #.
class Rich : Base {
    class Box : RichTextBox {
        protected override void WndProc(ref Message m) {
            char letter = m.Msg == 0x102 ? (char)(int)m.WParam : ' '; // WM_CHAR
            if (letter == '#') return;
            if (letter != 'l') { base.WndProc(ref m); return; }
            Message late = m;
            var timer = new System.Windows.Forms.Timer { Interval = 900 };
            timer.Tick += delegate { timer.Stop(); Take(late); };
            timer.Start();
        }
        void Take(Message m) { base.WndProc(ref m); }
    }

    public Rich(string[] a) : base(a) {
        var box = new Box { Dock = DockStyle.Fill, AccessibleName = "Rich" };
        box.TextChanged += delegate { Program.Say("Rich = " + box.Text); };
        Controls.Add(box);
    }
}

class Form1 : Base {
    int y = 10;

    T Put<T>(T control, string name, int height) where T : Control {
        control.Name = control.AccessibleName = name;
        control.SetBounds(150, y, 300, height);
        Controls.Add(control);
        y += height + 8;
        return control;
    }

    TextBox Field(string name, int height) {
        Controls.Add(new Label { Text = name, Left = 10, Top = y, Width = 130 });
        var box = new TextBox { Multiline = height > 30, AcceptsReturn = height > 30, AcceptsTab = height > 30, WordWrap = false };
        box.TextChanged += delegate { Program.Say(name + " = " + box.Text); };
        box.KeyDown += delegate(object sender, KeyEventArgs e) { Program.Say("key " + e.KeyData); };
        return Put(box, name, height);
    }

    Button Press(string name, EventHandler done) {
        var button = new Button { Text = name };
        button.Click += delegate(object sender, EventArgs e) { Program.Say("click " + name); if (done != null) done(sender, e); };
        return Put(button, name, 30);
    }

    void Later(int milliseconds) {
        var timer = new System.Windows.Forms.Timer { Interval = milliseconds };
        timer.Tick += delegate { timer.Stop(); new Question().ShowDialog(this); };
        timer.Start();
    }

    public Form1(string[] a) : base(a) {
        Field("Full name", 26);
        Field("Notes", 90);
        var secret = Field("Secret", 26);
        secret.UseSystemPasswordChar = true;
        var status = new Label { Text = "Not saved" };
        save = Press("Save", delegate { status.Text = "Saved"; });
        Press("Save later", delegate {
            var timer = new System.Windows.Forms.Timer { Interval = 700 };
            timer.Tick += delegate { timer.Stop(); status.Text = "Everything is saved"; };
            timer.Start();
        });
        Press("Ask", delegate { new Question().ShowDialog(this); });
        Press("Ask later", delegate { Later(1500); });
        Press("Delete", null);
        Press("Delete", null);
        Press("Closed", null).Enabled = false;
        Put(status, null, 24);
        var list = Put(new ListBox { IntegralHeight = false }, "Rows", 120);
        for (int i = 1; i <= 300; i++) list.Items.Add("Row " + i);
        list.SelectedIndexChanged += delegate { Program.Say("row " + list.SelectedItem); };
        list.KeyDown += delegate(object sender, KeyEventArgs e) {
            Program.Say("key " + e.KeyData);
            if (e.KeyCode == Keys.Delete) Later(200);
        };
        var code = Field("Code", 26);
        code.MaxLength = 4;
        code.TextChanged += delegate { if (code.TextLength == 4) secret.Focus(); }; // goes on by itself
        Press("Ask soon", delegate { Later(600); });
        Field("Address", 40).AcceptsTab = false;
        Field("PIN", 26).UseSystemPasswordChar = true;
    }
}

class Question : Form {
    public Question() {
        Text = "A question";
        AutoScaleMode = AutoScaleMode.None;
        StartPosition = FormStartPosition.CenterParent;
        Size = new Size(300, 160);
        var yes = new Button { Text = "Yes", DialogResult = DialogResult.Yes, Left = 90, Top = 40, Width = 100, Height = 30 };
        yes.Click += delegate { Program.Say("click Yes"); };
        Controls.Add(yes);
    }
}

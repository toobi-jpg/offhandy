// A program for the cases of --start with a path in app_tests.py. It writes each start to the file OWN PATH.log: its arguments and its folder.
// A document says in its text what happens: "splash": first a picture without a frame, and the window 8 s later. "nameless": the title does not
// name it. While the program runs, a new document goes to the window that is there, unless it says "new". "ignored": that one does nothing.
using System;
using System.Drawing;
using System.IO;
using System.Threading;
using System.Windows.Forms;

static class Opens {
    static readonly string Own = Application.ExecutablePath;

    static void Log(string what) { File.AppendAllText(Own + ".log", what + "\n"); }

    static Form Window(string title) {
        var form = new Form { Text = title, StartPosition = FormStartPosition.Manual, Location = new Point(200, 200), Size = new Size(500, 300), FormBorderStyle = FormBorderStyle.FixedSingle }; // with another size it would go to the side screen
        var names = new[] { "Mixer", "Play", "Stop", "Record", "Help" };
        for (var i = 0; i < names.Length; i++) {
            var name = names[i]; var button = new Button { Text = name, Top = 10 + 30 * i, Left = 10 };
            button.Click += delegate { Log("clicked " + name); }; form.Controls.Add(button);
        }
        return form;
    }

    [STAThread] static void Main(string[] args) {
        Log("start|" + string.Join("|", args) + "|" + Environment.CurrentDirectory);
        var file = args.Length > 0 ? args[0] : null; var text = file == null ? "" : File.ReadAllText(file); var next = Own + ".next"; bool first;
        using (new Mutex(true, "Offhandy" + Own.ToLowerInvariant().Replace('\\', '/'), out first)) {
            if (!first && file != null && !text.Contains("new")) { File.WriteAllText(next, text.Contains("ignored") ? "" : file); return; }
            if (text.Contains("splash")) {
                var picture = new Form { Text = "Opener", FormBorderStyle = FormBorderStyle.None, Size = new Size(300, 200), StartPosition = FormStartPosition.Manual };
                picture.Show(); for (var i = 0; i < 80; i++) { Application.DoEvents(); Thread.Sleep(100); }
                picture.Close();
            }
            var form = Window(file == null || text.Contains("nameless") ? "Opener" : Path.GetFileName(file) + " - Opener");
            var timer = new System.Windows.Forms.Timer { Interval = 100, Enabled = true };
            timer.Tick += delegate {
                if (!first || !File.Exists(next)) return;
                var name = File.ReadAllText(next); File.Delete(next); if (name != "") form.Text = Path.GetFileName(name) + " - Opener";
            };
            Application.Run(form);
        }
    }
}

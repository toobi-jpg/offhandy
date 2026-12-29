// Offhandy Bench: a small program with the kinds of controls that Windows programs have, for the tasks in tasks.py.
//   offhandy-bench.exe PAGE STORE.json
// STORE.json holds what the page begins with. The program writes it again when the user saves, so the checker reads there what was done.
using System;
using System.Collections;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.Versioning;
using System.Web.Script.Serialization;
using System.Windows.Forms;

[assembly: AssemblyTitle("Offhandy Bench")]
[assembly: AssemblyProduct("Offhandy Bench")]
[assembly: AssemblyVersion("1.0.0.0")]
[assembly: TargetFramework(".NETFramework,Version=v4.8")]  // or else Windows gives the controls the accessibility of 2010

static class Program
{
    static readonly JavaScriptSerializer Json = new JavaScriptSerializer();
    static string file;
    static Dictionary<string, object> store;

    [STAThread]
    static void Main(string[] args)
    {
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        if (args.Length == 2 && !args[1].EndsWith(".json"))
        {
            Others.Run(args[0], new IntPtr(long.Parse(args[1])));
            return;
        }
        if (args.Length == 2)
        {
            file = args[1];
            store = Json.Deserialize<Dictionary<string, object>>(File.ReadAllText(file));
        }
        // The page "stock" is the class StockWindow, so that a folder with more tasks can bring its own pages.
        Type page = Assembly.GetExecutingAssembly().GetTypes().FirstOrDefault(t => args.Length > 0 && t.Name.Equals(args[0] + "Window", StringComparison.OrdinalIgnoreCase));
        object window = page == null ? null : Activator.CreateInstance(page);
        if (window is Form) Application.Run((Form)window);
        else if (window != null) new System.Windows.Application().Run((System.Windows.Window)window);
        else MessageBox.Show("tasks.py opens the pages of this program.", "Offhandy Bench");
    }

    // A record or a list of records of the store. Changes go into the file with Save.
    public static Dictionary<string, object> Record(string name) { return (Dictionary<string, object>)store[name]; }
    public static List<Dictionary<string, object>> Records(string name) { return ((IEnumerable)store[name]).Cast<Dictionary<string, object>>().ToList(); }

    public static void Add(string list, Dictionary<string, object> record) { store[list] = Records(list).Concat(new[] { record }).ToList(); }

    public static void Save()
    {
        File.WriteAllText(file + ".new", Json.Serialize(store));
        File.Replace(file + ".new", file, null);
    }
}

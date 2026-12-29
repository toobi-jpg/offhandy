// Classic controls: menu bar, tabs, tree, list and drop-down lists, as programs have had them for twenty years.
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using System.Windows.Forms;

class StockWindow : Form
{
    readonly TreeView places = new TreeView { Dock = DockStyle.Fill, HideSelection = false, AccessibleName = "Places" };
    readonly ListView list = new ListView { Dock = DockStyle.Fill, View = View.Details, FullRowSelect = true, HideSelection = false, AccessibleName = "Items" };
    readonly StatusBar status = new StatusBar { Text = "Ready" };
    readonly List<Dictionary<string, object>> items = Program.Records("items");
    readonly Dictionary<string, object> settings = Program.Record("settings");

    public StockWindow()
    {
        Text = "Offhandy Bench";
        AutoScaleDimensions = new SizeF(96, 96);
        AutoScaleMode = AutoScaleMode.Dpi;
        ClientSize = new Size(900, 540);
        StartPosition = FormStartPosition.CenterScreen;

        var mark = new MenuItem("Mark &as", new[] { "Counted", "Damaged", "Missing" }.Select(state => new MenuItem(state, (s, e) => Mark(state))).ToArray());
        var clear = new MenuItem("&Clear mark", (s, e) => Mark(""));
        list.ContextMenu = new ContextMenu(new[] { mark.CloneMenu(), clear.CloneMenu() });
        mark.Enabled = clear.Enabled = false;
        list.SelectedIndexChanged += (s, e) => mark.Enabled = clear.Enabled = list.SelectedItems.Count > 0;
        Menu = new MainMenu(new[] {
            new MenuItem("&File", new[] { new MenuItem("&Save", (s, e) => Save(), Shortcut.CtrlS), new MenuItem("-"), new MenuItem("E&xit", (s, e) => Close()) }),
            new MenuItem("&Item", new[] { mark, clear }) });

        foreach (var hall in items.Select(i => (string)i["place"]).Distinct().GroupBy(p => p.Split('/')[0]))
            places.Nodes.Add(new TreeNode(hall.Key, hall.Select(p => new TreeNode(p.Split('/')[1]) { Name = p }).ToArray()));
        places.AfterSelect += (s, e) => ShowItems();
        list.Columns.Add("Item", 220);
        list.Columns.Add("Number", 120);
        list.Columns.Add("Amount", 90, HorizontalAlignment.Right);
        list.Columns.Add("State", 120);

        var split = new SplitContainer { Dock = DockStyle.Fill, SplitterDistance = 40 };
        split.Panel1.Controls.Add(places);
        split.Panel2.Controls.Add(list);
        var tabs = new TabControl { Dock = DockStyle.Fill };
        tabs.TabPages.Add(new TabPage("Stock"));
        tabs.TabPages.Add(new TabPage("Settings"));
        tabs.TabPages[0].Controls.Add(split);
        AddChoice(tabs.TabPages[1], 20, "Report language", "language", "English", "Danish", "Dutch", "French", "German", "Italian", "Spanish", "Swedish");
        AddChoice(tabs.TabPages[1], 60, "Paper size", "paper", "A3", "A4", "A5", "Legal", "Letter");
        var date = new CheckBox { Text = "Print the date on reports", Left = 20, Top = 100, Width = 300, Checked = (bool)settings["date"] };
        date.CheckedChanged += (s, e) => { settings["date"] = date.Checked; Changed(); };
        tabs.TabPages[1].Controls.Add(date);
        Controls.Add(tabs);
        Controls.Add(status);
    }

    void AddChoice(Control page, int top, string label, string key, params string[] values)
    {
        var box = new ComboBox { DropDownStyle = ComboBoxStyle.DropDownList, Left = 180, Top = top, Width = 200 };
        box.Items.AddRange(values);
        box.SelectedItem = settings[key];
        box.SelectedIndexChanged += (s, e) => { settings[key] = box.SelectedItem; Changed(); };
        page.Controls.Add(new Label { Text = label + ":", Left = 20, Top = top + 3, Width = 150 });
        page.Controls.Add(box);
    }

    void ShowItems()
    {
        list.SelectedItems.Clear();
        list.Items.Clear();
        foreach (var item in items.Where(i => (string)i["place"] == places.SelectedNode.Name))
            list.Items.Add(new ListViewItem(new[] { "name", "number", "amount", "state" }.Select(key => item[key].ToString()).ToArray()) { Tag = item });
    }

    void Mark(string state)
    {
        if (list.SelectedItems.Count == 0) return;
        foreach (ListViewItem row in list.SelectedItems)
        {
            ((Dictionary<string, object>)row.Tag)["state"] = state;
            row.SubItems[3].Text = state;
        }
        Changed();
    }

    void Changed() { status.Text = "Not saved yet"; }

    void Save()
    {
        Program.Save();
        status.Text = "Everything is saved";
    }
}

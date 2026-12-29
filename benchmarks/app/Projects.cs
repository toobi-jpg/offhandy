// Modern controls (WPF): a data grid that makes only the rows in view, a drop-down, a date with a calendar and a slider.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Data;
using System.Windows.Media;

class Project
{
    public string Name { get; set; }
    public string Owner { get; set; }
    public string Priority { get; set; }
    public string Due { get; set; }
    public string Progress { get; set; }
    public Dictionary<string, object> Record;

    public Project(Dictionary<string, object> record)
    {
        Record = record;
        Name = (string)record["name"];
        Owner = (string)record["owner"];
        Priority = (string)record["priority"];
        Due = DateTime.Parse((string)record["due"]).ToString("d MMM yyyy", CultureInfo.InvariantCulture);
        Progress = record["progress"] + " %";
    }

    public override string ToString() { return Name; }  // what a screen reader says for the row
}

class ProjectsWindow : Window
{
    readonly DataGrid grid = new DataGrid { AutoGenerateColumns = false, IsReadOnly = true, SelectionMode = DataGridSelectionMode.Single, HeadersVisibility = DataGridHeadersVisibility.Column, GridLinesVisibility = DataGridGridLinesVisibility.Horizontal, HorizontalGridLinesBrush = Brushes.Gainsboro, RowHeight = 30 };
    readonly TextBlock title = new TextBlock { Text = "Choose a project", FontSize = 20, TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 0, 0, 12) };
    readonly ComboBox priority = new ComboBox { ItemsSource = new[] { "Low", "Normal", "High", "Urgent" } };
    readonly DatePicker due = new DatePicker();
    readonly Slider progress = new Slider { Maximum = 100, SmallChange = 5, LargeChange = 10, TickFrequency = 5, IsSnapToTickEnabled = true, VerticalAlignment = VerticalAlignment.Center };
    readonly Button save = new Button { Content = "Save", Padding = new Thickness(24, 6, 24, 6), Margin = new Thickness(0, 20, 0, 12), HorizontalAlignment = HorizontalAlignment.Left };
    readonly TextBlock state = new TextBlock();
    readonly StackPanel form = new StackPanel { Margin = new Thickness(20), IsEnabled = false };

    public ProjectsWindow()
    {
        Title = "Offhandy Bench";
        Width = 960;
        Height = 600;
        FontSize = 14;
        WindowStartupLocation = WindowStartupLocation.CenterScreen;

        foreach (var name in new[] { "Name", "Owner", "Priority", "Due", "Progress" })
            grid.Columns.Add(new DataGridTextColumn { Header = name, Binding = new Binding(name), Width = new DataGridLength(name == "Name" ? 2 : 1, DataGridLengthUnitType.Star) });
        grid.ItemsSource = Program.Records("projects").Select(record => new Project(record)).ToList();
        grid.SelectionChanged += (s, e) => ShowProject();

        var percent = new TextBlock { Width = 48, TextAlignment = TextAlignment.Right };
        progress.ValueChanged += (s, e) => percent.Text = progress.Value + " %";
        percent.Text = "0 %";
        var line = new DockPanel();
        DockPanel.SetDock(percent, Dock.Right);
        line.Children.Add(percent);
        line.Children.Add(progress);
        form.Children.Add(title);
        AddField("_Priority", priority, priority);
        AddField("_Due date", due, due);
        AddField("P_rogress", progress, line);
        save.Click += (s, e) => SaveProject();
        form.Children.Add(save);
        form.Children.Add(state);

        var page = new Grid();
        page.ColumnDefinitions.Add(new ColumnDefinition());
        page.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(300) });
        page.Children.Add(grid);
        page.Children.Add(form);
        Grid.SetColumn(form, 1);
        Content = page;
    }

    void AddField(string text, Control field, UIElement line)
    {
        var label = new Label { Content = text, Target = field, Padding = new Thickness(0, 12, 0, 4) };
        System.Windows.Automation.AutomationProperties.SetLabeledBy(field, label);
        form.Children.Add(label);
        form.Children.Add(line);
    }

    void ShowProject()
    {
        var project = (Project)grid.SelectedItem;
        if (project == null) return;
        form.IsEnabled = true;
        title.Text = project.Name;
        priority.SelectedItem = project.Priority;
        due.SelectedDate = DateTime.Parse((string)project.Record["due"]);
        progress.Value = Convert.ToDouble(project.Record["progress"]);
        state.Text = "";
    }

    void SaveProject()
    {
        var record = ((Project)grid.SelectedItem).Record;
        if (due.SelectedDate == null) { state.Text = "Please give a due date."; return; }
        record["priority"] = priority.SelectedItem;
        record["due"] = due.SelectedDate.Value.ToString("yyyy-MM-dd");
        record["progress"] = (int)progress.Value;
        Program.Save();
        var all = (List<Project>)grid.ItemsSource;
        var at = all.IndexOf((Project)grid.SelectedItem); // not SelectedIndex: the table can be sorted
        all[at] = new Project(record);
        grid.Items.Refresh();
        grid.SelectedItem = all[at];
        state.Text = record["name"] + " is saved.";
    }
}

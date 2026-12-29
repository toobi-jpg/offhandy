// A drawing area without any controls: everything on it is painted by the program, as in maps, games and drawing programs.
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Linq;
using System.Windows.Forms;

class PlanWindow : Form
{
    readonly List<Dictionary<string, object>> rooms = Program.Records("rooms"), desks = Program.Records("desks"), things = Program.Records("things");
    readonly Rectangle save = new Rectangle(730, 466, 110, 36);
    readonly float zoom;
    Dictionary<string, object> held;
    Point grip;
    string state = "Click a desk to reserve it. Drag the things to where they belong.";

    public PlanWindow()
    {
        Text = "Offhandy Bench";
        zoom = DeviceDpi / 96f;
        ClientSize = new Size((int)(860 * zoom), (int)(520 * zoom));
        FormBorderStyle = FormBorderStyle.FixedSingle;
        MaximizeBox = false;
        DoubleBuffered = true;
        StartPosition = FormStartPosition.CenterScreen;
    }

    static Rectangle Box(Dictionary<string, object> item) { return new Rectangle((int)item["x"], (int)item["y"], (int)item["width"], (int)item["height"]); }
    static Dictionary<string, object> At(IEnumerable<Dictionary<string, object>> items, Point p) { return items.LastOrDefault(item => Box(item).Contains(p)); }
    Point Place(MouseEventArgs e) { return new Point((int)(e.X / zoom), (int)(e.Y / zoom)); }

    protected override void OnPaint(PaintEventArgs e)
    {
        var g = e.Graphics;
        g.ScaleTransform(zoom, zoom);
        g.SmoothingMode = SmoothingMode.AntiAlias;
        g.Clear(Color.White);
        using (var font = new Font("Segoe UI", 15, GraphicsUnit.Pixel))
        using (var bold = new Font("Segoe UI", 17, FontStyle.Bold, GraphicsUnit.Pixel))
        using (var wall = new Pen(Color.DimGray, 3))
        using (var middle = new StringFormat { Alignment = StringAlignment.Center, LineAlignment = StringAlignment.Center })
        {
            foreach (var room in rooms)
            {
                g.FillRectangle(Brushes.WhiteSmoke, Box(room));
                g.DrawRectangle(wall, Box(room));
                g.DrawString((string)room["name"], bold, Brushes.Black, (int)room["x"] + 10, (int)room["y"] + 8);
            }
            foreach (var desk in desks)
            {
                var taken = (bool)desk["taken"];
                g.FillRectangle(taken ? Brushes.IndianRed : Brushes.PaleGreen, Box(desk));
                g.DrawRectangle(Pens.DimGray, Box(desk));
                g.DrawString(desk["number"].ToString(), font, taken ? Brushes.White : Brushes.Black, Box(desk), middle);
            }
            foreach (var thing in things)
            {
                g.FillRectangle(Brushes.RoyalBlue, Box(thing));
                g.DrawString((string)thing["name"], font, Brushes.White, Box(thing), middle);
            }
            g.FillRectangle(Brushes.DarkSlateGray, save);
            g.DrawString("Save", bold, Brushes.White, save, middle);
            g.DrawString(state, font, Brushes.Black, 20, 474);
        }
    }

    protected override void OnMouseDown(MouseEventArgs e)
    {
        var p = Place(e);
        held = At(things, p);
        if (held != null) grip = new Point(p.X - (int)held["x"], p.Y - (int)held["y"]);
        else if (save.Contains(p)) SavePlan();
        else if (At(desks, p) != null) Reserve(At(desks, p));
    }

    protected override void OnMouseMove(MouseEventArgs e)
    {
        if (held == null) return;
        held["x"] = Place(e).X - grip.X;
        held["y"] = Place(e).Y - grip.Y;
        Invalidate();
    }

    protected override void OnMouseUp(MouseEventArgs e)
    {
        if (held == null) return;
        OnMouseMove(e);
        var box = Box(held);
        var room = At(rooms, new Point(box.X + box.Width / 2, box.Y + box.Height / 2));
        held["room"] = room == null ? "" : room["name"];
        held = null;
        Say("Not saved yet");
    }

    void Reserve(Dictionary<string, object> desk)
    {
        desk["taken"] = !(bool)desk["taken"];
        Say("Not saved yet");
    }

    void SavePlan()
    {
        Program.Save();
        Say("The plan is saved");
    }

    void Say(string text)
    {
        state = text;
        Invalidate();
    }
}
